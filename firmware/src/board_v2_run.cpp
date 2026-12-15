#include "board_v2_run.h"

#include <Arduino.h>
#include <esp_heap_caps.h>
#include <stdio.h>
#include <string.h>

#include "ble.h"
#include "brightness.h"
#include "clawd_director.h"
#include "desk_picker.h"
#include "icon_store.h"
#include "idle.h"
#include "mascot.h"
#include "multi_account.h"
#include "night.h"
#include "ota_ui.h"
#include "hal/sound_hal.h"
#include "ui.h"
#include "ui_v2.h"

#define HIDDEN_MAX 8
#define DESK_ASK_MS 15000UL   // a press waits this long for the app's answer

static ChatList  chats = {};
static bool      chats_have = false;
static char      hidden[HIDDEN_MAX][CHAT_ID_LEN + 1];
static uint8_t   hidden_n = 0;
static DeskState desk = {};
static bool      desk_asked = false;      // a press is waiting for the app's answer
static uint32_t  desk_asked_ms = 0;
static NightState night_state = {};
static NightCmd  night_cmd = {};
static bool      night_cmd_have = false;
static uint32_t  night_cmd_ms = 0;        // when night_cmd's time was right
static DeskPicker picker = {false, DESK_NONE, DESK_NONE, 0};
static bool      list_was_live = false;
static bool      chats_were_fresh = false;

static bool is_hidden(const char* id) {
    for (int i = 0; i < hidden_n; i++)
        if (!strcmp(hidden[i], id)) return true;
    return false;
}

// The chats to show: the app's, less the ones hidden here. A hidden id stays
// hidden while the app still lists it (the app hides it too, once it hears);
// one the app no longer lists is forgotten, so it shows again if it comes back.
static ChatList visible_chats(void) {
    ChatList v = chats;
    v.n = 0;
    for (int i = 0; i < chats.n; i++)
        if (!is_hidden(chats.c[i].id)) v.c[v.n++] = chats.c[i];
    // No stale entries past the end (a hidden chat's).
    for (int i = v.n; i < CHAT_MAX; i++) v.c[i] = Chat{};
    const int gone = chats.n - v.n;
    v.total = (uint8_t)(chats.total > gone ? chats.total - gone : v.n);
    if (v.total < v.n) v.total = v.n;
    return v;
}

static void forget_hidden_not_listed(void) {
    uint8_t keep = 0;
    for (int i = 0; i < hidden_n; i++) {
        bool listed = false;
        for (int j = 0; j < chats.n; j++) listed = listed || !strcmp(chats.c[j].id, hidden[i]);
        if (listed) memcpy(hidden[keep++], hidden[i], sizeof(hidden[0]));
    }
    hidden_n = keep;
}

// Which screen shows: night > chats > v2 rows > v1 cards > stock.
static void refresh_screens(void) {
    const uint32_t now = millis();
    const AccountList* list = account_list_live(now);
    const bool fresh = chats_have && chats_fresh(&chats, now);
    list_was_live = list != nullptr;
    chats_were_fresh = fresh;
    ChatList v = fresh ? visible_chats() : ChatList{};
    ui_v2_chats(fresh && v.n ? &v : nullptr);
    const bool v2_rows = ui_v2_capable() && list && list->n >= 2;
    ui_v2_rows(v2_rows ? list : nullptr);
    // A panel with v2 shows v1 cards only when v2 rows don't; elsewhere they
    // follow the list as before.
    ui_multi_show(v2_rows ? nullptr : list);
}

static void apply_night(void) {
    const bool on = night_state.on && night_cmd_have && ui_v2_capable();
    idle_set_night(on);
    brightness_set_night(on);
    director_set_night(on);   // Clawd goes still behind it (one Clawd: none over the clock)
    if (on) {
        NightCmd shown = night_cmd;
        shown.on = true;
        shown.epoch += (int64_t)((millis() - night_cmd_ms) / 1000);   // its time, now
        ui_v2_night(&shown);
    } else {
        ui_v2_night(nullptr);
    }
}

// The Desk Status the board can start a change from: one the app confirmed
// (a known word, not pending, not failed, no press of ours still waiting),
// with the owner's computer linked. DESK_NONE otherwise.
static DeskWord confirmed_desk(void) {
    if (!ui_v2_capable() || ble_get_state() != BLE_STATE_CONNECTED) return DESK_NONE;
    if (desk.pending || desk.failed || desk_asked) return DESK_NONE;
    return desk_word_parse(desk.state);
}

static void desk_toast_word(DeskWord w, const char* small) {
    const char* name = desk_word_name(w);
    char word[8];
    snprintf(word, sizeof(word), "%c%s", name[0] - 32, name + 1);
    ui_v2_toast(word, small, desk_rgb(name));
}

// Ask the app for `w`, once: the explicit state, never a cycle.
static void desk_ask(DeskWord w) {
    char json[32];
    snprintf(json, sizeof(json), "{\"desk\":\"%s\"}", desk_word_name(w));
    if (!ble_send_json(json)) {
        ui_v2_toast("Not connected", "Desk Status", 0x8A8A8A);
        return;
    }
    desk_asked = true;
    desk_asked_ms = millis();
    desk_toast_word(w, "Switching...");
}

static void picker_close(const char* why) {
    if (!picker.open && !ui_v2_picker_on()) return;
    desk_pick_cancel(&picker);
    ui_v2_picker(nullptr, 0, 0);
    if (why) ui_v2_toast("Cancelled", why, 0x8A8A8A);
}

void v2_setup(void) {
    ble_set_board_v2(ui_v2_capable());
    if (!ui_v2_capable()) return;
    uint8_t* mem = nullptr;
#ifdef BOARD_HAS_PSRAM
    mem = (uint8_t*)heap_caps_malloc(ICON_STORE_BYTES(ICON_SLOTS_MAX), MALLOC_CAP_SPIRAM);
#endif
    icon_store_init(mem, mem ? ICON_STORE_BYTES(ICON_SLOTS_MAX) : 0);
    icon_store_on_evict(ui_v2_icon_evicted);
    director_set_tap_hook([]() -> bool {
        // Nothing behind the Desk Status picker or the clock reacts.
        if (ui_v2_picker_on() || ui_v2_night_on()) return true;
        // The question's banner: a tap answers it, as on the stock screen.
        if (ui_v2_alert_on()) {
            ui_v2_alert(nullptr);
            ble_send_dismiss();
            return true;
        }
        // The screensaver's face covers the chats: the tap is for it.
        if (director_room() == ROOM_FACE) return false;
        if (!ui_v2_chats_visible()) return false;
        v2_hide_or_night();
        return true;
    });
}

bool v2_on_write(WriteKind kind, const char* json) {
    // A panel without board v2 takes the write and does nothing with it.
    if (!ui_v2_capable()) return true;
    switch (kind) {
    case W_CHATS: {
        ChatList l;
        if (!chats_parse(json, &l)) return false;
        l.heard_ms = millis();
        chats = l;
        chats_have = true;
        forget_hidden_not_listed();
        if (l.ding && visible_chats().n > 0) {
            if (v2_sound_ok()) {
                Serial.println("chat waiting — chime");
                sound_hal_chime();
            }
            idle_note_activity();
            // He waves from his seat (one Clawd: only when he's there).
            if (!ui_v2_night_on() && mascot_free()) mascot_act("waving", 2);
        }
        refresh_screens();
        return true;
    }
    case W_DESK: {
        DeskState d;
        if (!desk_parse(json, &d)) return false;
        const bool answer = desk_asked && !d.pending;
        if (desk_asked && d.pending) desk_asked_ms = millis();   // the app has it: wait for its answer afresh
        // The picker is bound to the status it opened on: any other answer
        // (changed elsewhere, pending, failed) closes it unsent.
        if (picker.open && (d.pending || d.failed || desk_word_parse(d.state) != picker.original))
            picker_close("Desk Status changed");
        desk = d;
        ui_v2_desk(&desk);
        if (answer) {
            desk_asked = false;
            if (d.failed) ui_v2_toast("Unavailable", "Desk Status", 0x8A8A8A);
            else if (d.state[0]) {
                char word[8];
                snprintf(word, sizeof(word), "%c%s", d.state[0] - 32, d.state + 1);
                ui_v2_toast(word, "Status updated", desk_rgb(d.state));
            }
        }
        return true;
    }
    case W_ICON:
        if (icon_chunk(json)) ui_v2_icons_changed();
        return true;   // a dropped chunk is still a write we read
    case W_NIGHT: {
        NightCmd n;
        if (!night_parse(json, &n)) return false;
        // The time, format and signals come with an "off" too (the app
        // seeds them), so a night clock turned on by hand has a time.
        if (n.on || n.epoch > 0) {
            night_cmd = n;
            night_cmd_have = true;
            night_cmd_ms = millis();
        }
        night_state = night_from_app(night_state, n.on);
        apply_night();
        return true;
    }
    case W_BRIGHT: {
        int8_t d, n;
        if (!bright_parse(json, &d, &n)) return false;
        brightness_set_levels(d, n);
        return true;
    }
    default:
        return false;
    }
}

void v2_list_changed(void) { refresh_screens(); }

void v2_link(bool connected) {
    if (connected) return;
    // Everything here was that computer's: the night clock stays (it's the
    // owner's choice, or the Mac locked), its time running on.
    chats = {};
    chats_have = false;
    hidden_n = 0;
    picker_close(nullptr);
    ui_v2_alert(nullptr);
    desk = {};
    desk_asked = false;
    ui_v2_desk(nullptr);
    icon_reset();
    refresh_screens();
}

void v2_tick(void) {
    const uint32_t now = millis();
    // A firmware update's screen took over: the picker under it is
    // forgotten, never sent unseen.
    if (picker.open && ota_ui_visible()) picker_close(nullptr);
    if (picker.open) {
        const DeskWord confirmed = confirmed_desk();
        const DeskWord send = desk_pick_tick(&picker, confirmed, now);
        if (picker.open) {
            ui_v2_picker(desk_word_name(picker.shown), desk_pick_left(&picker, now), DESK_PICK_MS);
        } else {
            ui_v2_picker(nullptr, 0, 0);
            if (send != DESK_NONE) desk_ask(send);
            else if (confirmed == DESK_NONE) ui_v2_toast("Cancelled", "Desk Status unavailable", 0x8A8A8A);
        }
    }
    // The list's 5 minutes and the chats' 90 s run out on their own.
    const bool live = account_list_live(now) != nullptr;
    const bool fresh = chats_have && chats_fresh(&chats, now);
    if (live != list_was_live || fresh != chats_were_fresh) refresh_screens();
    if (desk_asked && now - desk_asked_ms > DESK_ASK_MS) {
        desk_asked = false;
        ui_v2_toast("Unavailable", "Desk Status", 0x8A8A8A);
    }
    // A chat on screen whose icon the board doesn't hold: ask for it.
    static uint32_t last_ask_check = 0;
    if (fresh && ui_v2_chats_visible() && now - last_ask_check >= 1000) {
        last_ask_check = now;
        const char* keys[CHAT_MAX];
        const uint8_t n = ui_v2_visible_icons(keys);
        for (int i = 0; i < n; i++) {
            if (!icon_missing(keys[i], now)) continue;
            char json[32];
            snprintf(json, sizeof(json), "{\"need\":\"%s\"}", keys[i]);
            ble_send_json(json);
            break;   // one a second
        }
    }
}

void v2_desk_cycle(void) {
    if (!ui_v2_capable()) return;
    if (ble_get_state() != BLE_STATE_CONNECTED) {
        ui_v2_toast("Not connected", "Desk Status", 0x8A8A8A);
        return;
    }
    // Only from a confirmed status, and as the explicit next state.
    const DeskWord from = confirmed_desk();
    if (from == DESK_NONE) {
        ui_v2_toast(desk_asked || desk.pending ? "Wait" : "Unavailable", "Desk Status", 0x8A8A8A);
        return;
    }
    picker_close(nullptr);
    desk_ask((DeskWord)((from + 1) % 3));
}

void v2_tap(void) {
    if (!ui_v2_capable()) return;
    const uint32_t now = millis();
    idle_note_activity();
    switch (desk_pick_tap(&picker, confirmed_desk(), now)) {
    case PickTap::REFUSED:
        if (ble_get_state() == BLE_STATE_CONNECTED)
            ui_v2_toast(desk_asked || desk.pending ? "Wait" : "Unavailable", "Desk Status", 0x8A8A8A);
        return;
    case PickTap::OPENED:
    case PickTap::MOVED:
        ui_v2_picker(desk_word_name(picker.shown), DESK_PICK_MS, DESK_PICK_MS);
        return;
    }
}

void v2_hide_or_night(void) {
    if (!ui_v2_capable()) return;
    if (ui_v2_chats_visible()) {
        char ids[CHAT_MAX][CHAT_ID_LEN + 1];
        const uint8_t n = ui_v2_visible_ids(ids);
        if (!n) return;
        char json[96];
        int at = snprintf(json, sizeof(json), "{\"hide\":[");
        for (int i = 0; i < n; i++) {
            at += snprintf(json + at, sizeof(json) - at, "%s\"%s\"", i ? "," : "", ids[i]);
            if (hidden_n < HIDDEN_MAX && !is_hidden(ids[i])) strcpy(hidden[hidden_n++], ids[i]);
        }
        snprintf(json + at, sizeof(json) - at, "]}");
        ble_send_json(json);
        char small[24];
        snprintf(small, sizeof(small), n == 1 ? "%d chat" : "%d chats", n);
        ui_v2_toast("Hidden", small, 0x8A8A8A);
        refresh_screens();
        return;
    }
    // The night clock by hand. Its time: the app's last, else the header's.
    if (!night_cmd_have) {
        int64_t local;
        int fmt;
        if (!ui_clock_local(&local, &fmt)) {
            ui_v2_toast("No time yet", "Night clock", 0x8A8A8A);
            return;
        }
        night_cmd = {};
        night_cmd.epoch = local;
        night_cmd.utc_off_min = 0;
        night_cmd.fmt = (uint8_t)fmt;
        night_cmd.quiet_signals = true;
        night_cmd_have = true;
        night_cmd_ms = millis();
    }
    night_state = night_toggle(night_state);
    apply_night();
    ble_send_json(night_state.on ? "{\"night\":1}" : "{\"night\":0}");
    if (!night_state.on) ui_v2_toast("Day", "Night clock off", 0xC9C4B8);
}

void v2_brightness(void) {
    brightness_cycle();
    if (!ui_v2_capable()) return;
    const bool night = brightness_night();
    char json[40];
    snprintf(json, sizeof(json), "{\"br\":{\"m\":\"%s\",\"l\":%u}}", night ? "n" : "d", brightness_index());
    ble_send_json(json);
    ui_v2_toast(night ? "Night" : "Brightness", nullptr, 0xC9C4B8, brightness_index());
}

bool v2_sound_ok(void) {
    return !idle_quiet_for_sound() && !idle_in_quiet_hours() && !ui_v2_night_on();
}
