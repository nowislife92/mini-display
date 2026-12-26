#include "board_v2_run.h"

#include <ArduinoJson.h>
#include <Preferences.h>
#include "ding.h"
#include <Arduino.h>
#include <esp_heap_caps.h>
#include <stdio.h>
#include <string.h>

#include <time.h>
#include "weather.h"
#include "wifi_link.h"
#include "ble.h"
#include "brightness.h"
#include "clawd_director.h"
#include "desk_picker.h"
#include "icon_store.h"
#include "idle.h"
#include "mini_start.h"
#include "mascot.h"
#include "multi_account.h"
#include "night.h"
#include "ota_ui.h"
#include "hal/imu_hal.h"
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
static DeskState proposed = {};
static bool      desk_asked = false;      // a press is waiting for the app's answer
static uint32_t  desk_asked_ms = 0;
static ClockPreferences clock_prefs;
const ClockPreferences& v2_clock_prefs() { return clock_prefs; }

static bool store_clock(const ClockPreferences& next) {
    if (next == clock_prefs) return true;
    Preferences pref;
    if (!pref.begin("mini", false)) return false;
    const bool ok = pref.putBytes("clock_v1", &next, sizeof(next)) == sizeof(next);
    pref.end();
    if (ok) clock_prefs = next;
    return ok;
}

static NightState night_state = {};
static NightCmd  night_cmd = {};
static bool      night_cmd_have = false;
static uint32_t  night_cmd_ms = 0;        // when night_cmd's time was right
static DeskPicker picker = {false, DESK_NONE, DESK_NONE, 0};
static bool      list_was_live = false;
static bool      chats_were_fresh = false;

static void apply_night();
static uint32_t last_frame = 0;
static bool offline_shown = false;
static bool previewing = false;
static uint32_t preview_started = 0;
static bool offline_clock = true;
void v2_received() {
    last_frame = millis();
    if (offline_shown) {
        offline_shown = false;
        ui_v2_offline(false);
        apply_night();
    }
}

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

// A legacy app (and the One setting) sends usage without a list.
// Translate a real reading for the single-account view, never a dummy 0%.
static AccountList single{}, retained{};
static uint32_t single_at;
static bool single_live;
static void refresh_screens(void) {
    const uint32_t now = millis();
    const AccountList* list = account_list_live(now);
    const bool fresh = chats_have && chats_fresh(&chats, now);
    list_was_live = list != nullptr;
    chats_were_fresh = fresh;
    ChatList v = fresh ? visible_chats() : ChatList{};
    ui_v2_chats(fresh && v.n ? &v : nullptr);
    const AccountList* current = list && list->n ? list : single_live ? &single : nullptr;
    // Retained values are display-only. They never feed alerts or rate samples.
    if (current) {
        retained = *current;
        for (int i = 0; i < retained.n; ++i) retained.e[i].stale = true;
    }
    if (!current && !offline_clock && retained.n) current = &retained;
    ui_v2_rows(current);
}

void v2_usage(const UsageData& u) {
    if (!ui_v2_capable()) return;
    single_live = u.ok;
    single_at = millis();
    if (single_live) {
        single.n = 1;
        auto& a = single.e[0];
        a = {};
        const char* name = u.account[0] ? u.account : u.codex ? "Codex" : u.enterprise ? "Spend" : "Claude";
        snprintf(a.label, sizeof(a.label), "%.*s", MA_LABEL_MAX, name);
        a.weekly_pct = (int16_t)((u.enterprise ? u.session_pct : u.weekly_pct) + 0.5f);
        a.weekly_reset_mins = u.enterprise ? -1 : u.weekly_reset_mins;
        // Legacy pro frames encode a missing week as zero without a reset.
        if (!u.enterprise && !u.weekly_only && a.weekly_pct == 0 && a.weekly_reset_mins < 0)
            a.weekly_pct = -1;
        a.session_pct = u.enterprise || u.weekly_only ? -1 : (int16_t)(u.session_pct + 0.5f);
        a.session_reset_mins = u.session_reset_mins;
        a.codex = u.codex;
        a.in_use = true;
        a.fable_pct = u.fable_pct;
        a.expected_pct = a.out_mins = -1;
    }
    const auto* live = account_list_live(single_at);
    if (!previewing && (!live || !live->n)) refresh_screens();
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
    if (!ui_v2_capable() || link_state() != BLE_STATE_CONNECTED) return DESK_NONE;
    if (desk.pending || desk.failed || desk_asked) return DESK_NONE;
    return desk_word_parse(desk.state);
}

// Ask the app for `w`, once: the explicit state, never a cycle.
static void desk_ask(DeskWord w) {
    char json[32];
    snprintf(json, sizeof(json), "{\"desk\":\"%s\"}", desk_word_name(w));
    if (!link_send_json(json)) {
        ui_v2_toast("Not connected", "Desk Status");
        return;
    }
    desk_asked = true;
    desk_asked_ms = millis();
    proposed = {};
    proposed.pending = true;
    snprintf(proposed.state, sizeof(proposed.state), "%s", desk_word_name(w));
    ui_v2_desk(&proposed);
}

static void picker_close(const char* why) {
    if (!picker.open && !ui_v2_picker_on()) return;
    desk_pick_cancel(&picker);
    ui_v2_picker(nullptr);
    if (why) ui_v2_toast("Cancelled", why);
}

// The app's temporary mute, in memory only. It counts down here too, so it
// ends on time without the Mac.
static uint32_t muted_ms = 0, muted_at = 0;
static bool muted() {
    if (muted_ms && millis() - muted_at >= muted_ms) muted_ms = 0;
    return muted_ms != 0;
}
static uint8_t picks[sizeof(DING_DEFAULTS)];
static void play_pick(unsigned pick, bool preview = false) {
    if (!ding_pick_valid(pick) || (!pick && !preview) || (pick && !v2_sound_ok())) {
        if (preview) Serial.println("preview: quiet mode");
        return;
    }
    sound_hal_chime(pick, preview);
}

void v2_chime(unsigned event) {
    if (event < sizeof(picks)) play_pick(picks[event]);
}

static DisplayChoices saved_choices{false, true, true, 1};
static void store_choices(DisplayChoices choices) {
    if (saved_choices.encode() == choices.encode()) return;
    Preferences pref;
    if (!pref.begin("mini", false)) return;
    if (pref.putUChar("display", choices.encode()) == 1) saved_choices = choices;
    else Serial.println("Mini Display: unable to save display options");
    pref.end();
}

// Read-only serial audit. Never expose coordinates, profiles, keys or accounts.
void v2_report_settings() {
    const auto& w = weather_settings();
    Serial.printf(R"({"vol":%u,"sounds":[%u,%u,%u,%u,%u,%u],"used":%d,"knock":%d,"sens":%u,"away":%d,)"
                  R"("mute":%lu,"fmt":%u,"signals":%u,"hours":[%u,%u],"weather":[%u,%u,%u,%u],"network":%d})" "\n",
                  ding_volume(), picks[0], picks[1], picks[2], picks[3], picks[4], picks[5],
                  int(saved_choices.used), int(saved_choices.knock), saved_choices.sensitivity,
                  int(saved_choices.offline_clock), (unsigned long)(muted() ? (muted_ms - (millis() - muted_at)) / 1000 : 0), clock_prefs.fmt, clock_prefs.signals,
                  clock_prefs.from, clock_prefs.to, w.enabled, w.celsius, w.board, w.mac, int(*wifi_network() != 0));
}

static bool knocks_enabled = true;
bool v2_knocks_enabled() { return knocks_enabled; }

static void set_volume(uint8_t value) {
    static uint8_t saved = ding_volume();
    ding_volume() = value;
    if (saved == value) return;
    Preferences pref;
    if (pref.begin("mini", false)) {
        if (pref.putUChar("vol", value) == 1) saved = value;
        else Serial.println("Mini Display: volume save failed");
        pref.end();
    }
}

static bool mini_write(const char* json) {
    JsonDocument parsed;
    if (deserializeJson(parsed, json)) return false;
    const auto md = parsed["md"].as<JsonObjectConst>();
    if (!md) return false;
    const auto vol = md["vol"];
    if (!vol.isUnbound() && (!vol.is<uint8_t>() || !ding_volume_valid(vol.as<int>()))) return false;
    if (md["preview"].is<uint8_t>()) {
        if (!ding_pick_valid(md["preview"].as<uint8_t>())) return false;
        // A slider release carries its own gain so it never auditions the old setting.
        if (!vol.isUnbound()) set_volume(vol.as<uint8_t>());
        Serial.printf("preview: received at %lu ms, sound %u, level %u%%\n", (unsigned long)millis(),
                      md["preview"].as<unsigned>(), ding_volume());
        play_pick(md["preview"].as<uint8_t>(), true);
        return true;
    }
    // Only useful over Wi-Fi or Bluetooth: the cable is what doesn't answer.
    if (md["usb"].is<uint8_t>()) {
        if (md["usb"].as<uint8_t>() == 1) usb_reattach();
        return true;
    }
    const auto alert = md["alert"].as<JsonArrayConst>();
    if (alert) {
        const int i = alert[0] | -1;
        const int type = alert[1] | 0;
        const auto* list = account_list_live(millis());
        if (!list || i < 0 || i >= list->n || (type < 1 || type > 3) ||
            strcmp(list->e[i].label, alert[2] | ""))
            return false;
        if (type == 1 || type == 3) ui_v2_quota(i, type == 1);
        v2_chime(type);
        return true;
    }
    const auto sounds = md["sounds"].as<JsonArrayConst>();
    if (sounds.size() != 3) return false;
    uint8_t next[sizeof(picks)];
    memcpy(next, DING_DEFAULTS, sizeof(next));
    for (int i = 0; i < 3; i++) {
        if (!sounds[i].is<uint8_t>() || !ding_pick_valid(sounds[i].as<uint8_t>())) return false;
        next[i] = sounds[i].as<uint8_t>();
    }
    const auto extra = md["extra"].as<JsonArrayConst>();
    if (extra) {
        if (extra.size() != 3) return false;
        for (int i = 0; i < 3; ++i) {
            if (!extra[i].is<uint8_t>() || !ding_pick_valid(extra[i].as<uint8_t>())) return false;
            next[i + 3] = extra[i].as<uint8_t>();
        }
    }
    const auto mute = md["mute"];
    if (!mute.isUnbound() && (!mute.is<uint16_t>() || mute.as<uint16_t>() > 1440)) return false;
    const uint8_t sensitivity = md["sens"] | saved_choices.sensitivity;
    if (sensitivity > 2) return false;
    if (md["wx"].is<JsonArrayConst>()) {
        const auto data = md["wx"].as<JsonArrayConst>();
        if (data.size() != 5) return false;
        int32_t v[5];
        for (size_t i = 0; i < 5; ++i) {
            if (!data[i].is<int32_t>()) return false;
            v[i] = data[i].as<int32_t>();
        }
        WeatherOptions next_weather{};
        if (!weather_options(v, 5, next_weather)) return false;
        weather_configure(next_weather);
    } else if (!md["wx"].isUnbound()) {
        if (!md["wx"].isNull()) return false;
        weather_configure({});
    }
    if (!vol.isUnbound()) set_volume(vol.as<uint8_t>());
    const bool was_muted = muted();
    muted_ms = (mute | 0u) * 60000u;
    muted_at = millis();
    const bool sounds_before = picks[0] || picks[1] || picks[2] || picks[3] || picks[4] || picks[5];
    const bool knocks_before = knocks_enabled;
    // Tried again with every settings frame until it is saved.
    static bool picks_unsaved = false;
    if (memcmp(picks, next, sizeof(picks))) {
        memcpy(picks, next, sizeof(picks));
        picks_unsaved = true;
    }
    if (picks_unsaved) {
        Preferences pref;
        if (pref.begin("mini", false)) {
            picks_unsaved = pref.putBytes("sounds", picks, sizeof(picks)) != sizeof(picks);
            pref.end();
        }
    }
    const bool clock_before = offline_clock;
    const bool used = md["used"] | saved_choices.used;
    knocks_enabled = md["knock"] | saved_choices.knock;
    offline_clock = md["clock"] | saved_choices.offline_clock;
    if (clock_before != offline_clock) refresh_screens();
    const bool sounds_after = picks[0] || picks[1] || picks[2] || picks[3] || picks[4] || picks[5];
    if (was_muted != muted()) ui_v2_toggle(ToggleIcon::Sound, "Sounds", !muted());
    else if (sounds_before != sounds_after) ui_v2_toggle(ToggleIcon::Sound, "Sounds", sounds_after);
    else if (knocks_before != knocks_enabled) ui_v2_toggle(ToggleIcon::Knock, "Knocks", knocks_enabled);
    else if (clock_before != offline_clock) ui_v2_toggle(ToggleIcon::Clock, "Away clock", offline_clock);
    imu_hal_sensitivity(sensitivity);
    store_choices({used, knocks_enabled, offline_clock, sensitivity});
    ui_v2_meter(used, -1, nullptr, nullptr, 0, 0);
    int i = 0;
    for (auto row : md["rows"].as<JsonArrayConst>()) {
        if (i >= MA_MAX) break;
        auto points = row[2].as<JsonArrayConst>();
        uint8_t values[7] = {};
        if (points.size() == 7)
            for (int n = 0; n < 7; n++) {
                int x = points[n] | -1;
                if (x < 0 || x > 100) return false;
                values[n] = x;
            }
        ui_v2_meter(used, i++, row[0] | "", values, points.size() == 7 ? 7 : 0, row[1] | int64_t(0));
    }
    return true;
}

// Snapshot at the driver boundary. lv_indev_active() at the time the event
// bubbles can be another device, or already refer to a previous sample.
static lv_point_t press_point;
void v2_press_point(int x,int y){press_point={x,y};}
void v2_setup(void) {
    memcpy(picks, DING_DEFAULTS, sizeof(picks));
    ble_set_board_v2(ui_v2_capable());
    if (!ui_v2_capable()) return;
    Preferences pref;
    if (pref.begin("mini", true)) {
        ClockPreferences saved_clock;
        if (pref.getBytesLength("clock_v1") == sizeof(saved_clock) &&
            pref.getBytes("clock_v1", &saved_clock, sizeof(saved_clock)) == sizeof(saved_clock) &&
            saved_clock.valid()) clock_prefs = saved_clock;
        saved_choices = DisplayChoices::decode(pref.getUChar("display", 0xFF));
        const auto volume = pref.getUChar("vol", 100);
        if (ding_volume_valid(volume)) ding_volume() = volume;
        uint8_t saved[sizeof(picks)];
        const size_t count = pref.getBytesLength("sounds");
        if ((count == 3 || count == sizeof(picks)) && pref.getBytes("sounds", saved, count) == count)
            for (size_t i = 0; i < count; i++)
                if (ding_pick_valid(saved[i])) picks[i] = saved[i];
        pref.end();
    }
    weather_setup();
    knocks_enabled = saved_choices.knock;
    imu_hal_sensitivity(saved_choices.sensitivity);
    offline_clock = saved_choices.offline_clock;
    ui_v2_meter(saved_choices.used, -1, nullptr, nullptr, 0, 0);
    uint8_t* mem = nullptr;
#ifdef BOARD_HAS_PSRAM
    mem = (uint8_t*)heap_caps_malloc(ICON_STORE_BYTES(ICON_SLOTS_MAX), MALLOC_CAP_SPIRAM);
#endif
    icon_store_init(mem, mem ? ICON_STORE_BYTES(ICON_SLOTS_MAX) : 0);
    icon_store_on_evict(ui_v2_icon_evicted);
    director_set_tap_hook([]() -> bool {
        if (previewing) return true;
        const auto p=press_point;
        // Nothing behind the Desk Status picker or the clock reacts.
        if (picker.open) {
            {
                if (desk_pick_touch(&picker, p.x, p.y, millis()))
                    ui_v2_picker(desk_word_name(picker.shown));
            }
            return true;
        }
        if (ui_weather_tap(p.x, p.y)) return true;
        if (!ui_v2_picker_on() && ui_v2_desk_hit(p.x, p.y)) {
            v2_tap();
            return true;
        }
        if (ui_v2_picker_on() || !ui_v2_home_ready()) return true;
        // The screensaver's face covers the chats: the tap is for it.
        if (director_room() == ROOM_FACE) return false;
        if (!ui_v2_chats_visible()) {
            return ui_v2_detail_tap(p.x,p.y);
        }
        v2_hide_or_night();
        return true;
    });
}

bool v2_on_write(WriteKind kind, const char* json) {
    // A panel without board v2 takes the write and does nothing with it.
    if (!ui_v2_capable()) return true;
    switch (kind) {
    case W_MINI:
        return mini_write(json);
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
                v2_chime(0);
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
        // Keep displaying the choice while the app confirms it, without
        // replacing the last known state or extending the reply deadline.
        if (desk_asked && d.pending) return true;
        const bool refused = answer && (d.failed || strcmp(d.state, proposed.state) != 0);
        // The picker is bound to the status it opened on: any other answer
        // (changed elsewhere, pending, failed) closes it unsent.
        if (picker.open && (d.pending || d.failed || desk_word_parse(d.state) != picker.original))
            picker_close("Desk Status changed");
        if (!refused && d.state[0] && !d.failed && !d.pending &&
            (answer || (desk.state[0] && strcmp(desk.state, d.state)))) {
            ui_v2_desk_saved(d.state);
        }
        if (!refused || (!d.failed && d.state[0])) desk = d;
        ui_v2_desk(&desk);
        if (answer) {
            desk_asked = false;
            // Done: the pill shows it. Only a failure says so.
            if (refused) ui_v2_toast("Not changed", "Desk Status");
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
            if (!store_clock(n.prefs())) return false;
            night_cmd = n;
            night_cmd_have = true;
            night_cmd_ms = millis();
        }
        const bool was_night = night_state.on;
        night_state = night_from_app(night_state, n.on);
        apply_night();
        if (was_night != night_state.on)
            ui_v2_toggle(ToggleIcon::Night, "Night clock", night_state.on);
        return true;
    }
    case W_BRIGHT: {
        int8_t d, n, mode, mac;
        uint32_t ack;
        if (!bright_parse(json, &d, &n, &mode, &mac, &ack)) return false;
        const uint8_t was = brightness_index();
        if (!brightness_receive(d, n, mode, mac, ack)) return false;
        if (mode==2 && was != brightness_index()) ui_v2_toast("Brightness saved", nullptr);
        return true;
    }
    default:
        return false;
    }
}

void v2_list_changed(void) {
    if (!account_list_live(millis())) retained = {};
    refresh_screens();
}

void v2_link(bool connected) {
    // A link transition isn't a reading or a heartbeat.
    if (connected) return;
    account_list_clear();
    single_live = false;
    // Everything here was that computer's: the night clock stays (it's the
    // owner's choice, or the Mac locked), its time running on.
    chats = {};
    chats_have = false;
    hidden_n = 0;
    picker_close(nullptr);
    ui_v2_question(nullptr);
    desk = {};
    desk_asked = false;
    ui_v2_desk(nullptr);
    icon_reset();
    refresh_screens();
}

void v2_forget() {
    ui_v2_meter(saved_choices.used, -1, nullptr, nullptr, 0, 0);
    retained = {};
    knocks_enabled = saved_choices.knock;
    imu_hal_sensitivity(saved_choices.sensitivity);
    offline_clock = saved_choices.offline_clock;
    offline_shown = false;
    last_frame = millis();
    night_state = {};
    night_cmd_have = false;
    ui_v2_offline(false);
    apply_night();
    v2_link(false);
    ui_v2_desk(&desk);  // also forget the last confirmed offline indicator
}

void v2_tick(void) {
    const uint32_t now = millis();
    static uint32_t sampled;
    if (now - sampled >= 1000) {
        sampled = now;
        int fmt;
        int64_t local;
        struct tm t = {};
        bool valid=false;
        if (wifi_clock_valid()) {
            time_t utc=time(nullptr);
            valid=localtime_r(&utc,&t) != nullptr;
        } else if (ui_clock_local(&local,&fmt)) {
            time_t wall=(time_t)local;
            valid=gmtime_r(&wall,&t) != nullptr;
        }
        weather_tick();
        auto& delivery = weather_delivery();
        const auto notice = delivery.notice;
        if (notice != WeatherNotice::None) {
            char title[48];
            if (notice == WeatherNotice::Rain) {
                const auto& f = weather_reading();
                snprintf(title, sizeof(title), "Rain in %d min", f.rain_in - weather_age(f, time(nullptr)));
            } else
                strcpy(title, "Freezing tonight");
            if (!delivery.relayed) {
                char event[84];
                snprintf(event, sizeof(event), "{\"weather\":\"%s\"}", title);
                delivery.relayed = !weather_settings().mac || link_send_json(event);
            }
            const bool shown = weather_settings().board && !delivery.shown && !picker.open && !ota_ui_visible() && ui_weather_alert(title);
            if (shown) v2_chime(5);
            // Not `now`: a notice that began during this pass would look ancient.
            delivery.finish(shown || !weather_settings().board, millis());
        }
        brightness_tick(valid ? t.tm_yday : -1, t.tm_hour*60 + t.tm_min);
    }
    if (previewing && (now - preview_started > 8000 || ota_ui_visible())) v2_preview("clear");
    if (ui_v2_capable() && (ble_has_owner() || *wifi_network()) && offline_clock && !offline_shown && now - last_frame >= (last_frame ? 20000u : 120000u) && !ota_ui_visible()) {
        offline_shown = true;
        picker_close(nullptr);
        idle_set_night(true);
        director_set_night(true);
        ui_v2_offline(true);
    }
    // A firmware update's screen took over: the picker under it is
    // forgotten, never sent unseen.
    if (picker.open && ota_ui_visible()) picker_close(nullptr);
    if (picker.open) {
        const DeskWord confirmed = confirmed_desk();
        const DeskWord send = desk_pick_tick(&picker, confirmed, now);
        if (!picker.open) {
            ui_v2_picker(nullptr);
            if (send != DESK_NONE) desk_ask(send);
            else if (confirmed == DESK_NONE) ui_v2_toast("Cancelled", "Desk Status unavailable");
        }
    }
    imu_hal_picking(picker.open && knocks_enabled);
    if (single_live && now - single_at > MA_TTL_MS) {
        single_live = false;
        refresh_screens();
    }
    // The list's 5 minutes and the chats' 90 s run out on their own.
    const bool live = account_list_live(now) != nullptr;
    const bool fresh = chats_have && chats_fresh(&chats, now);
    if (live != list_was_live || fresh != chats_were_fresh) refresh_screens();
    if (desk_asked && now - desk_asked_ms > DESK_ASK_MS) {
        desk_asked = false;
        ui_v2_desk(&desk);
        ui_v2_toast("Unavailable", "Desk Status");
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
            link_send_json(json);
            break;   // one a second
        }
    }
}

// Serial QA only. Draw fixtures without changing the live list, the desk
// picker state, network credentials, brightness, or any provider's reading.
static bool confirm_open = false;
void v2_block_input(bool on) {
    confirm_open = on;
    if (on) {
        picker_close(nullptr);
        v2_preview("clear");
    }
}
void v2_preview(const char* mode) {
    if (!ui_v2_capable()) return;
#ifndef MINI_WIFI
    // Simulator-only weather does not touch this Mac's location or the network.
    if (!strncmp(mode, "weather", 7)) {
        Forecast f{};
        const auto now = weather_now();
        f.at = now - 240;
        f.day = strcmp(mode, "weather-freeze") != 0;
        f.now = 50;
        f.high = 72;
        f.low = -5;
        f.tonight = -15;
        f.code = 3;
        const int64_t midnight = now / 86400 * 86400;
        f.sunrise = midnight + 7 * 3600 + 12 * 60;
        f.sunset = midnight + 16 * 3600 + 32 * 60;
        f.low_at = midnight + 29 * 3600;
        f.rain_in = 24;
        f.rain_chance = 80;
        f.rain_until = now / 3600 * 3600 + 2 * 3600 + 20 * 60;
        for (int i = 0; i < 12; i++)
            f.hours[i] = {(now / 3600 + i + 1) * 3600, int16_t(65 - i * 5),
                          uint8_t(i < 2 ? 61 : 3), uint8_t(i < 2 ? 80 : 10)};
        if (!strcmp(mode, "weather-stale")) f.at -= 3000;
        weather_preview(f, WeatherNotice::None);
        if (!strcmp(mode, "weather-rain")) ui_weather_alert("Rain in 20 min");
        if (!strcmp(mode, "weather-freeze")) ui_weather_alert("Freezing tonight");
        return;
    }
#endif
    if (!strncmp(mode, "toggle-", 7) && !confirm_open && !picker.open && !ota_ui_visible()) {
        const char* kind = mode + 7;
        bool on = strstr(kind,"-on") != nullptr;
        if (!strncmp(kind,"sound-",6)) ui_v2_toggle(ToggleIcon::Sound, "Sounds", on);
        if (!strncmp(kind,"night-",6)) ui_v2_toggle(ToggleIcon::Night, "Night clock", on);
        if (!strncmp(kind,"knock-",6)) ui_v2_toggle(ToggleIcon::Knock, "Knocks", on);
        return;
    }
    if (!strcmp(mode, "back") && !confirm_open && !picker.open && !ota_ui_visible() && ui_v2_home_ready()) {
        ui_v2_quota(0, true);
        return;
    }
    if (previewing) {
        previewing = false;
        mini_start_preview("clear");
        ui_v2_joining(nullptr);
        ui_v2_picker(nullptr);
        ui_v2_offline(offline_shown);
        ui_v2_desk(&desk);
        refresh_screens();
        apply_night();
    }
    if (confirm_open || !strcmp(mode, "clear") || ota_ui_visible() || picker.open) return;
    preview_started = millis();
    previewing = true;
    mini_start_preview(mode);
    ui_v2_offline(false);
    ui_v2_night(nullptr);
    ui_v2_chats(nullptr);
    // Visual QA only. Never write the Mac's state or arm the picker.
    if (!strncmp(mode, "desk-", 5) && desk_word_parse(mode + 5) != DESK_NONE) {
        DeskState shown{};
        snprintf(shown.state, sizeof(shown.state), "%s", mode + 5);
        ui_v2_desk(&shown);
        return;
    }
    if (!strcmp(mode, "home") || !strcmp(mode, "one") || !strcmp(mode, "sample")) {
        AccountList list{};
        account_list_parse(
            R"({"ma":[{"n":"Personal","w":72,"wr":1460,"e":70,"u":1,"s":42,"wf":22},{"n":"Codex","w":83,"wr":3750,"e":48,"o":551},{"n":"Work","w":100,"wr":5400,"o":0},{"n":"Studio","w":100,"wr":1080,"o":0}]})",
            &list);
        if (!strcmp(mode, "one")) list.n = 1;
        ui_v2_rows(&list);
        if (!strcmp(mode, "sample")) ui_v2_detail_tap(100, 160);
    } else if (!strcmp(mode, "chat") || !strcmp(mode, "several") || !strcmp(mode, "night-all")) {
        ChatList l{};
        chats_parse(
            R"({"wc":{"r":1,"n":5,"c":[["deadbeef","Mini Display","main","Board layout review","","MD","505048"],["abcde123","Status","test","Design check","","S","ab344d"],["b1b2b3b4","Dev","api","Final results","","D","527694"]]}})",
            &l);
        if (!strcmp(mode, "chat")) l.n = l.total = 1;
        const bool all = !strcmp(mode, "night-all");
        if (all) l.total = l.n;
        ui_v2_chats(&l);
        if (!all) return;
        // Display-only night check. Leave the actual chat queue and desk
        // setting alone, and keep the board's clock and live weather.
        DeskState sample{};
        snprintf(sample.state, sizeof(sample.state), "phone");
        ui_v2_desk(&sample);
    } else if (!strcmp(mode, "picker"))
        ui_v2_picker("phone");
    if (!strcmp(mode, "night") || !strcmp(mode, "night-all")) {
        NightCmd shown = night_cmd;
        if (!strcmp(mode, "night-all")) shown.quiet_signals = true;
        shown.on = true;
        shown.epoch = night_cmd_have ? night_cmd.epoch + (millis() - night_cmd_ms) / 1000 : 1797375600;
        if (!night_cmd_have) shown.fmt = 12;
        ui_v2_night(&shown);
    } else if (!strcmp(mode, "offline"))
        ui_v2_offline(true);
    else if (!strcmp(mode, "wifi"))
        ui_v2_joining("Studio");
    else if (!strcmp(mode, "failed"))
        ui_v2_join_failed();
    else if (!strcmp(mode, "bright"))
        ui_v2_toast("Brightness", nullptr, 6);
    else if (!strcmp(mode, "detail"))
        ui_v2_detail_tap(100, 160);
    else if (!strcmp(mode, "back"))
        ui_v2_quota(0, true);
    else if (!strcmp(mode, "status"))
        ui_v2_desk_saved("phone");
}

void v2_desk_cycle(void) {
    v2_tap();
}

void v2_tap(void) {
    if (confirm_open || !ui_v2_desk_ready() || previewing) return;
    const uint32_t now = millis();
    idle_note_activity();
    switch (desk_pick_tap(&picker, confirmed_desk(), now)) {
    case PickTap::REFUSED:
        if (link_state() == BLE_STATE_CONNECTED)
            ui_v2_toast(desk_asked || desk.pending ? "Wait" : "Unavailable", "Desk Status");
        else
            ui_v2_toast("Reconnect your Mac", nullptr);
        return;
    case PickTap::OPENED:
    case PickTap::MOVED:
        ui_v2_picker(desk_word_name(picker.shown));
        return;
    }
}

void v2_hide_or_night(void) {
    if (!ui_v2_capable() || previewing) return;
    if (ui_v2_chats_visible()) {
        if (ui_v2_dismiss_question()) {
            link_send_json("{\"dismiss\":true}");
            return;
        }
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
        link_send_json(json);
        char small[24];
        snprintf(small, sizeof(small), n == 1 ? "%d chat" : "%d chats", n);
        ui_v2_toast("Hidden", small);
        refresh_screens();
        return;
    }
    // The night clock by hand. Its time: the app's last, else the header's.
    if (!night_cmd_have) {
        int64_t local;
        int fmt;
        if (!ui_clock_local(&local, &fmt)) {
            ui_v2_toast("No time yet", "Night clock");
            return;
        }
        night_cmd = {};
        night_cmd.epoch = local;
        night_cmd.utc_off_min = 0;
        night_cmd.fmt = (uint8_t)fmt;
        night_cmd.quiet_signals = clock_prefs.signals;
        night_cmd_have = true;
        night_cmd_ms = millis();
    }
    night_state = night_toggle(night_state);
    apply_night();
    link_send_json(night_state.on ? "{\"night\":1}" : "{\"night\":0}");
    ui_v2_toggle(ToggleIcon::Night, "Night clock", night_state.on);
}

void v2_brightness(void) {
    brightness_cycle();
    if (!ui_v2_capable()) return;
    const bool night = brightness_night();
    ui_v2_toast(night ? "Night" : "Brightness", nullptr, brightness_index());
}

bool v2_sound_ok(void) {
    return !muted() && !idle_quiet_for_sound() && !idle_in_quiet_hours() && !ui_v2_night_on();
}
