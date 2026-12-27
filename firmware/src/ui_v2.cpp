#include <algorithm>
#include "hal/imu_hal.h"
#include "ota_ui.h"
#include "depth.h"
#include "notice.h"
#include "claude_mark.h"
#include "desk_picker.h"
#include "ui_v2.h"

#include <Arduino.h>
#include <stdio.h>
#include <string.h>

#include "icon_store.h"
#include "layout.h"
#include "theme.h"
#include "ui.h"
#include <math.h>
#include "weather.h"
#include "board_v2_run.h"
#include "wifi_link.h"

// The night clock stays dark in both appearances.
#define V2_DARK_DIM   lv_color_hex(0x8F8D88)
#define V2_NIGHT_SIG  lv_color_hex(0xB4B4B4)
#define V2_RESET      lv_color_hex(0xC4C4C4)   // a row's reset line
#define V2_PAD        18      // text inset inside a row or card

static const Layout* LP = nullptr;   // ui.cpp's layout; nullptr: no v2 here
#define L (*LP)

static lv_obj_t *rows_group, *chats_group;

// ---- Chat cards.
struct Card {
    lv_obj_t *panel, *icon, *badge, *badge_lbl, *sub, *title;
    lv_image_dsc_t dsc;
    char icon_key[ICON_KEY_LEN + 1];   // the icon drawn, "" for the badge
};
static Card cards[CHAT_MAX];
static lv_obj_t* more_lbl = nullptr;

// ---- Header.
static lv_obj_t* clock_lbl = nullptr;
static lv_obj_t* ampm_lbl = nullptr;
static lv_obj_t* pill = nullptr;

// ---- Overlays.
static lv_obj_t* night_group = nullptr;
static lv_obj_t* night_row = nullptr;
static lv_obj_t* night_h = nullptr;
static lv_obj_t* night_colon = nullptr;
static lv_obj_t* night_m = nullptr;
static lv_obj_t* night_ampm = nullptr;
static bool night_dirty = false;
static lv_obj_t* night_date = nullptr;
static lv_obj_t* night_sig = nullptr;
static lv_obj_t* night_sig_desk_dot = nullptr;
static lv_obj_t* night_sig_desk = nullptr;
static lv_obj_t* night_sig_chat_dot = nullptr;
static lv_obj_t* night_sig_chat = nullptr;
static lv_obj_t* toast = nullptr;
static uint32_t  toast_until = 0;
static BoardNotice notice_card;
static bool      toast_on = false;
static lv_obj_t* picker = nullptr;
static bool      picker_on = false;
static char      picker_state[8] = "";

// ---- State.
static AccountList row_list = {};
static bool        rows_on = false;
static ChatList    chat_list = {};
static bool        chats_on = false;
static DeskState   desk = {};
static NightCmd    night = {};
static uint32_t    night_base_ms = 0;
static int         night_last_min = -1;
static bool        showing = false;
static char        clock_shown[36] = "";

static int lh(const lv_font_t* f) { return lv_font_get_line_height(f); }

// Hidden or shown, touching the object only on a change (a redundant flag
// change still invalidates it).
static void show(lv_obj_t* o, bool on) {
    if (!o || lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN) != on) return;
    if (on) lv_obj_clear_flag(o, LV_OBJ_FLAG_HIDDEN);
    else    lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

static lv_obj_t* bare(lv_obj_t* parent) {
    lv_obj_t* o = lv_obj_create(parent);
    lv_obj_remove_style_all(o);
    lv_obj_clear_flag(o, (lv_obj_flag_t)(LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE));
    lv_obj_add_flag(o, LV_OBJ_FLAG_EVENT_BUBBLE);
    return o;
}

static lv_obj_t* label(lv_obj_t* parent, const lv_font_t* f, lv_color_t c) {
    lv_obj_t* l = lv_label_create(parent);
    lv_obj_set_style_text_font(l, f, 0);
    lv_obj_set_style_text_color(l, c, 0);
    lv_label_set_text(l, "");
    lv_obj_add_flag(l, LV_OBJ_FLAG_EVENT_BUBBLE);
    return l;
}

static lv_obj_t* dot(lv_obj_t* parent, int size, lv_color_t c) {
    lv_obj_t* d = bare(parent);
    lv_obj_set_size(d, size, size);
    lv_obj_set_style_radius(d, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_color(d, c, 0);
    lv_obj_set_style_bg_opa(d, LV_OPA_COVER, 0);
    return d;
}

// H3 and the transient screens use one LVGL layer each. No framebuffer or
// duplicate set of labels is allocated for the individual accounts.
#include "mascot.h"
#include <time.h>
#include "mini_draw.h"
#include "mini_start.h"
static lv_obj_t *detail_layer, *link_mark;
static bool used_mode = false, offline = false, joining = false, join_failed = false;
static int transport = 0, detail = -1, level_shown = -1;
static uint32_t detail_at, picker_left, picker_started, joining_at;
static int last_offline_min = -1;
static char banner[72], network[33];
static uint32_t banner_dot = 0;
enum class QuotaPill { None, Back, Limit };
static QuotaPill quota_pill;
// An offline clock may show the last confirmed state. It never enters
// the command path, which requires a live response from the Mac.
static DeskState last_confirmed = {};
struct DeskMark {
    const char* title;
    uint32_t rgb;
};
static DeskMark desk_mark(const char* state) {
    if (!strcmp(state, "here"))  return {"Here", 0x9FBF7A};
    if (!strcmp(state, "phone")) return {"Phone", 0xE0A458};
    if (!strcmp(state, "away"))  return {"Away", 0x8F8D88};
    return {"", 0};
}
static ToggleIcon toggle_icon = ToggleIcon::None;
static bool toggle_value;
static uint8_t graph[MA_MAX][7], graph_count[MA_MAX];
static char graph_name[MA_MAX][MA_LABEL_MAX + 1];
static int64_t reset_at[MA_MAX];
static void duration(char* s, size_t size, const char* prefix, int m) {
    if (m < 0)
        snprintf(s, size, "%s --", prefix);
    else if (m >= 1440)
        snprintf(s, size, "%s %dd %dh", prefix, m / 1440, m / 60 % 24);
    else if (m >= 60)
        snprintf(s, size, "%s %dh %dm", prefix, m / 60, m % 60);
    else
        snprintf(s, size, "%s %dm", prefix, m);
}
// Pace and fill use the same direction, independent of the raw used labels.
static void meter(lv_layer_t* g, int x, int y, int w, int h, int used, int pace, bool show_used) {
    if (used < 0) return;
    const bool spent = used >= 100;
    const int pct = spent ? 100 : show_used ? used : 100 - used;
    const auto fill = spent ? lv_color_hex(light() ? 0xEBD3CC : 0x3A2420) : THEME_ACCENT;
    box(g, x, y, w, h, THEME_BAR_BG, 4);
    box(g, x, y, w * pct / 100, h, fill, 4);
    if (!spent && pace >= 0) {
        const int pos = show_used ? bounded_pct(pace) : 100 - bounded_pct(pace);
        box(g, x + (w - 3) * pos / 100, y - 3, 3, h + 6, THEME_TEXT, 1);
    }
}

static void account_name(lv_layer_t* g, const char* name, const lv_font_t* font, int x, int y, int width,
                         bool dot) {
    char label[MA_LABEL_MAX + 4];
    snprintf(label, sizeof(label), "%s", name);
    const int room = width - (dot ? 16 : 0);
    for (int len = strlen(label); len > 0 && layout_text_width(font, label) > room; --len)
        strcpy(label + len - 1, "...");
    word(g, x, y, font, THEME_TEXT, label);
    if (dot) box(g, x + layout_text_width(font, label) + 6, y + lh(font) / 2 - 4, 8, 8, THEME_ACCENT, 4);
}
static lv_color_t usage_ink(int pct, int out, lv_color_t normal) {
    if (pct < 0) return THEME_DIM;
    if (pct >= 100) return THEME_RED;
    return out > 0 ? THEME_AMBER : normal;
}

// Home with one account and the tapped detail share the same header and body.
static void draw_account(lv_layer_t* g, int index) {
    const auto& a = row_list.e[index];
    const bool session_only = a.weekly_pct < 0 && a.session_pct >= 0;
    const int primary = session_only ? a.session_pct : a.weekly_pct;
    const int reset = session_only ? a.session_reset_mins : a.weekly_reset_mins;
    const int bars = (a.session_pct >= 0) + (a.weekly_pct >= 0) + (a.fable_pct >= 0);
    const bool dense = bars == 3;
    account_name(g, a.label, FONT(28), 32, 74, a.stale ? 322 : 416, false);
    if (a.stale) word(g, 386, 79, FONT(20), THEME_AMBER, "Stale");
    if (primary < 0) {
        word(g, 0, 200, FONT(24), THEME_DIM, "No reading", 480);
        return;
    }
    char s[80];
    const int out = session_only || primary >= 100 ? 0 : a.out_mins;
    const int y = dense ? 99 : 105;
    snprintf(s, sizeof(s), "%d%%", used_mode ? primary : 100 - bounded_pct(primary));
    const auto* font = layout_text_width(FONT(96), s) <= 334 ? FONT(96) : FONT(52);
    const int baseline = y + 80;
    word(g, 32, baseline - lh(font) + font->base_line, font, usage_ink(primary, out, THEME_TEXT), s);
    word(g, 40 + layout_text_width(font, s), baseline - lh(FONT(26)) + FONT(26)->base_line,
         FONT(26), THEME_DIM, used_mode ? "used" : "left");
    int64_t epoch;
    int fmt;
    const int reset_y = dense ? 192 : bars == 2 ? 201 : 213;
    const bool matched = !strcmp(graph_name[index], a.label);
    if (reset >= 0 && ui_clock_local(&epoch, &fmt)) {
        time_t at = epoch + reset * 60;
        if (!session_only && matched && reset_at[index] > 0) at = reset_at[index];
        struct tm t;
        gmtime_r(&at, &t);
        char day[12], clock[20];
        strftime(day, sizeof(day), "%a", &t);
        strftime(clock, sizeof(clock), fmt == 12 ? "%I:%M %p" : "%H:%M", &t);
        snprintf(s, sizeof(s), "Resets %s %s", day, clock + (fmt == 12 && clock[0] == '0'));
    } else {
        duration(s, sizeof(s), "Resets", reset);
    }
    word(g, 32, reset_y, FONT(26), THEME_TEXT, s);
    if (out > 0)
        duration(s, sizeof(s), "Out in", a.out_mins);
    else
        snprintf(s, sizeof(s), "%s", primary >= 100 ? "Limit reached" : session_only ? "5-hour limit"
                                       : a.expected_pct >= 3 ? "Won't run out" : "Pace unknown");
    word(g, 32, reset_y + 31, FONT(24), usage_ink(primary, out, THEME_DIM), s);

    // Retain all measured lanes, tightening only the vertical gaps for two or three.
    int row = dense ? 253 : bars == 2 ? 269 : 296;
    const int values[] = {a.weekly_pct, a.session_pct, a.fable_pct};
    const char* names[] = {"Weekly", "5-hour", "Fable"};
    for (int i = 0; i < 3; i++) {
        if (values[i] < 0) continue;
        word(g, 32, row, FONT(22), THEME_TEXT, names[i]);
        snprintf(s, sizeof(s), "%d%% left", 100 - bounded_pct(values[i]));
        word(g, 448 - layout_text_width(FONT(22), s), row, FONT(22), THEME_DIM, s);
        meter(g, 32, row + (dense ? 25 : 30), 416, 8, values[i], i == 0 ? a.expected_pct : -1, false);
        row += dense ? 39 : 47;
    }

    const bool data = matched && graph_count[index] == 7;
    const int top = dense ? 395 : 384;
    word(g, 32, top - 27, FONT(20), THEME_DIM, data ? "Last 7 days" : "No daily history");
    if (data) {
        auto height = [&](int i) { return top + 62 - graph[index][i] * 62 / 100; };
        for (int i = 1; i < 7; i++)
            stroke(g, 32 + 416 * (i - 1) / 6, height(i - 1), 32 + 416 * i / 6, height(i), THEME_ACCENT, 4);
        box(g, 442, height(6) - 6, 12, 12, THEME_ACCENT, 6);
    }
}
static bool capturing_home;
static void draw_tiles(lv_event_t* event) {
    if (!capturing_home && (detail >= 0 || joining || offline || night.on || startup_visible())) return;
    lv_layer_t* g = lv_event_get_layer(event);
    if (row_list.n == 1) {
        draw_account(g, 0);
        return;
    }
    for (int i = 0; i < row_list.n; i++) {
        auto t = layout_tile(i, row_list.n);
        const auto& a = row_list.e[i];
        // Without a weekly number the 5-hour one stands in, named as such, like in the detail.
        const bool session_only = a.weekly_pct < 0 && a.session_pct >= 0;
        const int pct = session_only ? a.session_pct : a.weekly_pct;
        const int reset = session_only ? a.session_reset_mins : a.weekly_reset_mins;
        const int out = session_only ? 0 : a.out_mins;
        const bool known = pct >= 0, spent = pct >= 100, short_row = row_list.n == 3;
        const int x = t.x + 12, y = t.y + 12, w = t.w - 24;
        if (t.x > 20) box(g, t.x, t.y, 1, t.h, hair());
        if (t.y > 76) box(g, t.x, t.y, t.w, 1, hair());
        account_name(g, a.label, L.v2_name_font, x, y, short_row ? 204 : w, a.in_use);
        char s[50] = "--";
        if (known) snprintf(s, sizeof(s), "%d%%", used_mode ? pct : 100 - bounded_pct(pct));
        word(g, x, y + (short_row ? 25 : 31), L.v2_pct_font,
                 a.stale ? THEME_DIM : usage_ink(pct, out, THEME_TEXT), s);
        meter(g, x, y + (short_row ? 90 : 94), w, 7, pct, session_only ? -1 : a.expected_pct, used_mode);
        int rx = short_row ? x + 216 : x, ry = y + (short_row ? 17 : 111);
        if (known && reset >= 0) {
            duration(s, sizeof(s), spent ? "Back in" : "Resets", reset);
            word(g, rx, ry, FONT(20), spent ? THEME_TEXT : THEME_DIM, s);
        }
        if (!known)
            snprintf(s, sizeof(s), "No reading");
        else if (a.stale)
            snprintf(s, sizeof(s), "Stale");
        else if (spent)
            snprintf(s, sizeof(s), "Limit reached");
        else if (session_only)
            snprintf(s, sizeof(s), "5-hour limit");
        else if (out > 0)
            duration(s, sizeof(s), "Out in", out);
        else
            snprintf(s, sizeof(s), "%s", a.expected_pct >= 3 ? "Won't run out" : "Pace unknown");
        // Keep the last reading legible. A stale forecast cannot describe the current pace.
        word(g, rx, ry + 25, FONT(20), a.stale ? THEME_DIM : usage_ink(pct, out, THEME_DIM), s);
    }
}
static void symbol(lv_layer_t* g, int x, int y, int state, lv_color_t color) {
    if (state == 3) {
        stroke(g,x-3,y-9,x-3,y-4,color); stroke(g,x+3,y-9,x+3,y-4,color);
        box(g,x-6,y-4,12,9,color,3);stroke(g,x,y+4,x,y+9,color);
    } else if (state == 1) {
        stroke(g, x, y - 9, x, y + 9, color);
        stroke(g, x, y - 9, x + 6, y - 4, color);
        stroke(g, x + 6, y - 4, x - 5, y + 5, color);
        stroke(g, x, y + 9, x + 6, y + 4, color);
        stroke(g, x + 6, y + 4, x - 5, y - 5, color);
    } else {
        for (int i = 0; i < 3; i++) {
            int w = 9 - i * 3, h = y - 7 + i * 5;
            stroke(g, x - w, h + 3, x - w / 2, h + 1, color);
            stroke(g, x - w / 2, h + 1, x + w / 2, h + 1, color);
            stroke(g, x + w / 2, h + 1, x + w, h + 3, color);
        }
        box(g, x - 1, y + 7, 3, 3, color, 2);
        if (!state) stroke(g, x - 9, y - 9, x + 9, y + 9, color);
    }
}
static HeaderFit header_fit{};
#include "weather_draw.inc"
static void draw_link(lv_event_t* e) {
    auto* g = lv_event_get_layer(e);
    symbol(g, header_fit.link_center, 36, transport,
           transport ? lv_color_mix(THEME_TEXT, THEME_BG, 179) : faint());
    const int age = weather_age_now();
    if (age >= 0 && header_fit.weather_end > header_fit.weather_x) {
        const auto ink = age >= 45 ? THEME_DIM : THEME_TEXT;
        const int r = header_fit.weather_diameter / 2;
        wx_symbol(g, header_fit.weather_x + r, 36, r, weather_reading().code, ink, THEME_BG);
        wx_temp(g, header_fit.temperature_x, L.v2_clock_y, weather_reading().now, 30, ink, THEME_BG);
    }
}
static void draw_detail(lv_event_t* event) {
    lv_layer_t* g = lv_event_get_layer(event);
    char s[80];
    if (joining) {
        const lv_color_t ink = join_failed ? THEME_RED : THEME_TEXT;
        box(g, 0, 0, 480, 480, THEME_BG);
        for (int r = 40; r >= 12; r -= 14) {
            lv_draw_arc_dsc_t d;
            lv_draw_arc_dsc_init(&d);
            d.center = {240,181};
            d.radius = r;
            d.width = 5;
            d.color = ink;
            d.start_angle = 226;
            d.end_angle = 314;
            d.rounded = 1;
            lv_draw_arc(g,&d);
        }
        box(g,237,178,6,6,ink,3);
        if (join_failed) {
            stroke(g,208,133,262,187,THEME_BG,8);
            stroke(g,213,133,267,187,ink,5);
        }
        word(g, 0, 210, FONT(36), THEME_TEXT, join_failed ? "Couldn't join Wi-Fi" : "Joining Wi-Fi", 480);
        word(g, 0, 260, join_failed || layout_text_width(FONT(24), network) < 437 ? FONT(24) : FONT(16),
             THEME_DIM, join_failed ? "Check the password in the app" : network, 480);
        if (!join_failed) {
            box(g, 150, 312, 180, 4, hair(), 2);
            box(g, 150, 312, 72, 4, THEME_TEXT, 2);
        }
        word(g, 0, 425, FONT(16), THEME_DIM, "Bluetooth stays on as a backup", 480);
        return;
    }
    if (offline) {
        box(g, 0, 0, 480, 480, lv_color_black());
        int64_t epoch = 0;
        int fmt = 24;
        bool available = ui_clock_local(&epoch, &fmt);
        time_t utc = time(nullptr);
        struct tm tmv = {};
        if (transport != 1 && utc > 1700000000 && wifi_clock_valid()) {
            localtime_r(&utc, &tmv);
            available = true;
        } else if (available) {
            time_t local = epoch;
            gmtime_r(&local, &tmv);
        }
        if (available) {
            strftime(s, sizeof(s), fmt == 12 ? "%I:%M" : "%H:%M", &tmv);
            word(g, 0, 132, FONT(132), lv_color_hex(0xEEECE7), fmt == 12 && s[0] == '0' ? s + 1 : s, 480);
            strftime(s, sizeof(s), "%A, %B %e", &tmv);
            word(g, 0, 297, FONT(24), V2_DARK_DIM, s, 480);
        }
        if (available) wx_line(g, 325);
        if (available && last_confirmed.state[0]) {
            const auto mark = desk_mark(last_confirmed.state);
            const int x = (480 - 24 - layout_text_width(FONT(20), mark.title)) / 2;
            box(g, x, 365, 14, 14, lv_color_hex(mark.rgb), 7);
            word(g, x + 24, 372 - lh(FONT(20)) / 2, FONT(20), V2_NIGHT_SIG, mark.title);
        }
        int y = available ? 412 : 226;
        symbol(g, 161, y + 10, 0, lv_color_hex(0x777570));
        word(g, 182, y, FONT(16), V2_DARK_DIM, "Mac is offline");
        return;
    }
    if (detail < 0 || detail >= row_list.n) return;
    box(g, 0, 72, 480, 408, THEME_BG);
    draw_account(g, detail);
}
static void draw_toggle(lv_layer_t* g) {
    const auto ink = lv_color_hex(0xEEECE7), grey = V2_DARK_DIM, black = lv_color_black();
    const int name_width = layout_text_width(FONT(24), banner);
    const int w = name_width + 174, x = (480 - w) / 2, y = 36;
    box(g, x, y - 26, w, 52, lv_color_hex(0x333333), 26);
    box(g, x + 1, y - 25, w - 2, 50, black, 25);
    const int cx = x + 31;
    if (toggle_icon == ToggleIcon::Night) {
        box(g,cx-10,y-10,20,20,ink,10);
        box(g,cx-8,y-8,16,16,black,8);
        box(g,cx-3,y-14,18,18,ink,9);
        box(g,cx-1,y-16,20,18,black,9);
        box(g,cx+10,y-14,10,20,black);
    } else if (toggle_icon == ToggleIcon::Sound) {
        box(g,cx-8,y-9,16,17,ink,8);
        box(g,cx-8,y-2,16,9,ink);
        box(g,cx-6,y-7,12,14,black,6);
        box(g,cx-6,y-2,12,8,black);
        stroke(g,cx-9,y+6,cx+9,y+6,ink,2);
        box(g,cx-3,y+9,6,2,ink,1);
    } else if (toggle_icon == ToggleIcon::Knock) {
        for (int i=0; i<3; ++i) {
            const int d = 4 + i*3;
            stroke(g,cx-d,y-d,cx-d-3,y,ink,2);
            stroke(g,cx-d-3,y,cx-d,y+d,ink,2);
            stroke(g,cx+d,y-d,cx+d+3,y,ink,2);
            stroke(g,cx+d+3,y,cx+d,y+d,ink,2);
        }
        box(g,cx-2,y-2,4,4,ink,2);
    } else if (toggle_icon == ToggleIcon::Face) {
        box(g,cx-10,y-9,20,18,ink,5);
        box(g,cx-8,y-7,16,14,black,3);
        for (int dx = -4; dx <= 4; dx+=8) box(g,cx+dx-1,y-3,2,6,ink,1);
    } else {
        box(g,cx-10,y-10,20,20,ink,10);
        box(g,cx-8,y-8,16,16,black,8);
        stroke(g,cx,y-5,cx,y,ink,2);
        stroke(g,cx,y,cx+4,y+3,ink,2);
    }
    word(g,x+52,y-lh(FONT(24))/2,FONT(24),ink,banner);
    word(g,x+name_width+62,y-lh(FONT(20))/2,FONT(20),toggle_value ? ink : grey,toggle_value ? "On" : "Off",38);
    const int start=x+w-66;
    box(g,start,y-13,46,26,toggle_value ? ink : lv_color_hex(0x4A4A48),13);
    if (!toggle_value) box(g,start+1,y-12,44,24,lv_color_hex(0x2A2A28),12);
    box(g,start+(toggle_value ? 23 : 3),y-10,20,20,toggle_value ? black : grey,10);
}

static void draw_popup(lv_event_t* e) {
    auto g = lv_event_get_layer(e);
    auto white = lv_color_hex(0xEEECE7), dim = lv_color_hex(0xA8A6A0), edge = lv_color_hex(0x333333);
    if (level_shown >= 0) {
        box(g, 60, 306, 360, 134, edge, 22);
        box(g, 61, 307, 358, 132, lv_color_black(), 21);
        box(g, 91, 353, 14, 14, white, 7);
        box(g, 93, 355, 10, 10, lv_color_black(), 5);
        for (int i = 0; i < 8; i++) {
            float t = i * 0.785398f;
            stroke(g, 98 + 10 * cosf(t), 360 + 10 * sinf(t), 98 + 14 * cosf(t), 360 + 14 * sinf(t), white);
        }
        word(g, 123, 345, FONT(20), dim, "Brightness");
        char n[6];
        snprintf(n, sizeof(n), "%d", level_shown + 1);
        word(g, 390 - layout_text_width(FONT(44), n), 328, FONT(44), white, n);
        for (int i = 0; i < 10; i++)
            box(g, 83 + 32 * i, 400, 26, 10, i <= level_shown ? white : edge, 5);
    } else {
        if (quota_pill != QuotaPill::None) {
            const bool pale = !night.on && light();
            const auto* font = layout_text_width(FONT(24), banner) <= 384 ? FONT(24) : FONT(18);
            const int w = 80 + layout_text_width(font, banner);
            const int x = (480 - w) / 2;
            box(g, 0, 0, 480, 72, night.on ? lv_color_black() : THEME_BG);
            box(g, x, 10, w, 52, lv_color_hex(pale ? 0xE2E0DB : 0x333333), 26);
            box(g, x + 1, 11, w - 2, 50, pale ? lv_color_white() : lv_color_black(), 25);
            if (quota_pill == QuotaPill::Back) {
                const auto ok = lv_color_hex(pale ? 0x4F7A2E : 0x9FBF7A);
                stroke(g, x+27, 36, x+32, 41, ok, 2);
                stroke(g, x+32, 41, x+41, 32, ok, 2);
            } else {
                box(g, x + 27, 29, 14, 14, lv_color_hex(pale ? 0xB8432F : 0xE07060), 7);
            }
            word(g, x + 56, 36 - lh(font) / 2, font, night.on ? V2_NIGHT_SIG : THEME_TEXT, banner);
            return;
        }
        box(g, 0, 0, 480, 72, lv_color_black());
        if (toggle_icon != ToggleIcon::None) {
            draw_toggle(g);
            return;
        }
        auto font = layout_text_width(FONT(24), banner) > 355 ? FONT(18) : FONT(24);
        int w = layout_text_width(font, banner) + (banner_dot ? 76 : 44), x = (480 - w) / 2;
        box(g, x, 10, w, 52, edge, 26);
        box(g, x + 1, 11, w - 2, 50, lv_color_black(), 25);
        if (banner_dot) {
            box(g, x + 23, 29, 14, 14, lv_color_hex(banner_dot), 7);
        }
        word(g, x + (banner_dot ? 50 : 22), 36 - lh(font) / 2, font, white, banner);
    }
}
static void draw_picker(lv_event_t* e) {
    auto g = lv_event_get_layer(e);
    auto orange = lv_color_hex(0xD97757);
    box(g, 0, 0, 480, 480, lv_color_black());
    word(g, 40, 64, FONT(16), V2_RESET, "D E S K   S T A T U S");
    const char* states[] = {"here", "phone", "away"};
    for (int i = 0; i < 3; i++) {
        const auto mark = desk_mark(states[i]);
        bool selected = !strcmp(picker_state, states[i]);
        word(g, 69, 108 + i * 72, FONT(44), selected ? lv_color_hex(0xEEECE7) : V2_DARK_DIM, mark.title);
        if (selected) box(g, 40, 128 + i * 72, 14, 14, lv_color_hex(mark.rgb), 7);
    }
    box(g, 40, 374, 400, 6, lv_color_hex(0x1E1E1E), 3);
    const int width = desk_bar_pixels(picker_left);
    if (width >= 6) {
        box(g, 40, 374, width, 6, orange, 3);
    } else if (width) {
        for (int row = 0; row < 6; ++row) {
            const int inset = desk_bar_inset(row);
            const int end = std::min(width, 6 - inset);
            if (end > inset) box(g, 40 + inset, 374 + row, end - inset, 1, orange);
        }
    }
    char s[56];
    snprintf(s, sizeof(s), "Knock to change    saves in %u s", (unsigned)((picker_left + 999) / 1000));
    box(g, 45 + layout_text_width(FONT(18), "Knock to change"), 404, 3, 3, V2_RESET, 2);
    word(g, 40, 394, FONT(18), V2_RESET, s);
}

// ---- Chats ------------------------------------------------------------------
// Waiting chats take the whole screen: one is drawn big and centred (icon,
// who's asking, the chat's name); several are a plain list, hairlines
// between, four rows and a "+N more" line. Names shrink to fit rather than
// being cut.

#define V2_HERO_ICON 72 // the one chat's icon, the 36 px art scaled up
#define V2_HAIRLINE  lv_color_hex(0x2A2A2A)

static void build_card(Card& c, lv_obj_t* parent) {
    c.panel = bare(parent);
    lv_obj_set_style_border_color(c.panel, V2_HAIRLINE, 0);
    lv_obj_set_style_border_side(c.panel, LV_BORDER_SIDE_TOP, 0);
    lv_obj_set_style_border_opa(c.panel, LV_OPA_COVER, 0);
    c.icon = lv_image_create(c.panel);
    lv_image_set_inner_align(c.icon, LV_IMAGE_ALIGN_STRETCH);
    lv_obj_add_flag(c.icon, (lv_obj_flag_t)(LV_OBJ_FLAG_HIDDEN | LV_OBJ_FLAG_EVENT_BUBBLE));
    c.badge = bare(c.panel);
    lv_obj_set_style_bg_opa(c.badge, LV_OPA_COVER, 0);
    c.badge_lbl = label(c.badge, L.v2_sub_font, lv_color_white());
    c.sub = label(c.panel, FONT(18), THEME_DIM);
    lv_label_set_long_mode(c.sub, LV_LABEL_LONG_DOT);
    c.title = label(c.panel, L.v2_title_font, THEME_TEXT);
    lv_label_set_long_mode(c.title, LV_LABEL_LONG_DOT);
    c.icon_key[0] = '\0';
}

static void icon_box(Card& c, int x, int y, int side) {
    lv_obj_set_size(c.icon, side, side);
    lv_obj_set_pos(c.icon, x, y);
    lv_obj_set_size(c.badge, side, side);
    lv_obj_set_pos(c.badge, x, y);
    lv_obj_set_style_radius(c.badge, side / 4, 0);
    lv_obj_set_style_text_font(c.badge_lbl, side > ICON_SIDE ? FONT(18) : L.v2_sub_font, 0);
}

static void card_text(Card& c, const Chat& ch) {
    char sub[CHAT_PROJ_MAX + CHAT_WS_MAX + 4];
    if (ch.ws[0]) snprintf(sub, sizeof(sub), "%s / %s", ch.proj, ch.ws);
    else          snprintf(sub, sizeof(sub), "%s", ch.proj);
    lv_label_set_text(c.sub, sub);
    lv_label_set_text(c.title, ch.title[0] ? ch.title : "Waiting");
}

// Chat cards and standalone notices share a centred title, icon and source.
static void place_hero(Card& c, const Chat& ch, const LayoutRect& area, const char* message = nullptr) {
    lv_obj_set_pos(c.panel, area.x, area.y);
    lv_obj_set_size(c.panel, area.w, area.h);
    lv_obj_set_style_border_width(c.panel, 0, 0);
    card_text(c, ch);
    if (message) lv_label_set_text(c.title, message);
    const char* title = lv_label_get_text(c.title);
    const int w = area.w - 2 * V2_PAD;
    const lv_font_t* sf = FONT(28);
    const lv_font_t* tf = FONT(36);
    int title_h = (message ? 5 : 2) * lh(tf);
    for (int i = 0; i < 3; i++) {
        lv_point_t sz;
        lv_text_get_size(&sz, title, L.v2_fit[i], 0, 0, w, LV_TEXT_FLAG_NONE);
        if (sz.y <= 2 * lh(L.v2_fit[i])) {
            tf = L.v2_fit[i];
            title_h = sz.y;
            break;
        }
    }
    lv_obj_set_style_text_font(c.sub, sf, 0);
    lv_obj_set_style_text_font(c.title, tf, 0);
    lv_obj_set_style_text_align(c.sub, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_align(c.title, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(c.title, message ? LV_LABEL_LONG_DOT : LV_LABEL_LONG_WRAP);
    const int gap = 16;
    const int block = V2_HERO_ICON + gap + lh(sf) + 4 + title_h;
    int y = (area.h - block) / 2 - 12;   // a touch above centre: optical
    if (y < 0) y = 0;
    icon_box(c, (area.w - V2_HERO_ICON) / 2, y, V2_HERO_ICON);
    y += V2_HERO_ICON + gap;
    lv_obj_set_size(c.sub, w, lh(sf));
    lv_obj_set_pos(c.sub, V2_PAD, y);
    y += lh(sf) + 4;
    lv_obj_set_size(c.title, w, title_h);
    lv_obj_set_pos(c.title, V2_PAD, y);
}

// One of several: the icon beside who's asking over the chat's name (36 px,
// else 28 or 24 to fit; past that it ends in "...").
static void place_list_row(Card& c, const Chat& ch, const LayoutRect& r, bool first, const lv_font_t* tf) {
    lv_obj_set_pos(c.panel, r.x, r.y);
    lv_obj_set_size(c.panel, r.w, r.h);
    lv_obj_set_style_border_width(c.panel, first ? 0 : 1, 0);
    card_text(c, ch);
    const int icon_x = V2_PAD, text_x = icon_x + 44 + 16;
    const int w = r.w - text_x - V2_PAD;
    const lv_font_t* sf = FONT(24);
    lv_obj_set_style_text_font(c.sub, sf, 0);
    lv_obj_set_style_text_font(c.title, tf, 0);
    lv_obj_set_style_text_align(c.sub, LV_TEXT_ALIGN_LEFT, 0);
    lv_obj_set_style_text_align(c.title, LV_TEXT_ALIGN_LEFT, 0);
    lv_label_set_long_mode(c.title, LV_LABEL_LONG_DOT);
    const int block = lh(sf) + lh(tf);
    const int top = (r.h - block) / 2;
    icon_box(c, icon_x, (r.h - 44) / 2, 44);
    lv_obj_set_size(c.sub, w, lh(sf));
    lv_obj_set_pos(c.sub, text_x, top);
    lv_obj_set_size(c.title, w, lh(tf));
    lv_obj_set_pos(c.title, text_x, top + lh(sf));
}

static void init_icon_dsc(lv_image_dsc_t* dsc, const uint8_t* data) {
    memset(dsc, 0, sizeof(*dsc));
    dsc->header.w = ICON_SIDE;
    dsc->header.h = ICON_SIDE;
    dsc->header.cf = LV_COLOR_FORMAT_RGB565A8;
    dsc->header.stride = ICON_SIDE * 2;
    dsc->data = data;
    dsc->data_size = ICON_BYTES;
}

static void draw_card_badge(Card& c, const Chat& ch) {
    c.icon_key[0] = '\0';
    lv_image_set_src(c.icon, nullptr);
    lv_obj_add_flag(c.icon, LV_OBJ_FLAG_HIDDEN);
    lv_obj_set_style_bg_color(c.badge, lv_color_hex(ch.badge_rgb), 0);
    lv_obj_set_style_text_color(c.badge_lbl, lv_color_hex(theme_badge_ink(ch.badge_rgb)), 0);
    lv_label_set_text(c.badge_lbl, ch.badge[0] ? ch.badge : "?");
    lv_obj_center(c.badge_lbl);
    lv_obj_clear_flag(c.badge, LV_OBJ_FLAG_HIDDEN);
}

// The project's icon when the board holds it, else its initials on its colour.
static void draw_card_icon(Card& c, const Chat& ch, const uint8_t* data = nullptr) {
    if (!data && ch.icon[0]) data = icon_get(ch.icon);
    if (data) {
        init_icon_dsc(&c.dsc, data);
        lv_image_set_src(c.icon, &c.dsc);
        lv_obj_invalidate(c.icon);   // a slot reused for another icon keeps its address
        strcpy(c.icon_key, ch.icon);
        lv_obj_clear_flag(c.icon, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(c.badge, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    draw_card_badge(c, ch);
}

// ---- Header ------------------------------------------------------------------

static int waiting_count() { return chats_on ? std::max(int(chat_list.total), int(chat_list.n)) : 0; }
static char status_title[16];
static void draw_desk_indicator(lv_event_t* e) {
    const auto mark = desk_mark(desk.state);
    const int n = waiting_count();
    if (!n && !mark.rgb) return;
    const int x = header_fit.status_x + 22;
    auto g = lv_event_get_layer(e);
    box(g, x - 22, 30, 13, 13, n ? THEME_ACCENT : lv_color_hex(mark.rgb), 7);
    word(g, x, L.v2_clock_y, L.v2_pill_font, !n && desk.pending ? THEME_DIM : THEME_TEXT, status_title);
}

static void draw_header(void) {
    if (!clock_lbl) return;
    const bool notice = weather_open && *weather_headline;
    char hm[6] = "", ap[3] = "", temp[12] = "";
    const bool clock = showing && ui_clock_text(hm, ap);
    if (!notice && weather_age_now() >= 0)
        snprintf(temp, sizeof(temp), "%d", wx_degrees(weather_reading().now));
    char key[sizeof(clock_shown)];
    const int n = waiting_count();
    snprintf(key, sizeof(key), "%s/%s/%s/%d/%s", hm, ap, temp, notice ? -1 : n, desk.state);
    if (showing && strcmp(key, clock_shown)) {
        strcpy(clock_shown, key);
        if (n) {
            snprintf(status_title, sizeof(status_title), n == 1 ? "%d chat" : "%d chats", n);
            if (layout_text_width(L.v2_pill_font, status_title) + 22 > L.v2_pill_box.w)
                snprintf(status_title, sizeof(status_title), "%d+", n);
        } else {
            snprintf(status_title, sizeof(status_title), "%s", desk_mark(desk.state).title);
        }
        header_fit = layout_header(hm, ap, temp, status_title);
        if (n > 1 && header_fit.seat_width < 36) {
            snprintf(status_title, sizeof(status_title), "%d+", n);
            header_fit = layout_header(hm, ap, temp, status_title);
        }
        lv_label_set_text(clock_lbl, hm);
        lv_label_set_text(ampm_lbl, ap);
        const auto* cf = L.v2_clock_font;
        const auto* af = L.v2_ampm_font;
        const int base = L.v2_clock_y + cf->line_height - cf->base_line;
        const int x = L.v2_clock_x + layout_text_width(cf, hm) + 5;
        lv_obj_set_pos(ampm_lbl, x, base - (af->line_height - af->base_line));
        mascot_header(notice ? 196 : header_fit.seat, notice ? 48 : header_fit.seat_width);
        lv_obj_invalidate(link_mark);
        lv_obj_invalidate(pill);
    }
    if (!showing) clock_shown[0] = 0;
    show(clock_lbl, clock);
    show(ampm_lbl, clock && *ap);
    show(link_mark, showing && !notice);
    show(pill, showing && !notice && (chats_on || desk.state[0]));
}

// ---- Which v2 screen ---------------------------------------------------------

static int cards_shown(void);

uint8_t ui_v2_visible_icons(const char* out[CHAT_MAX]) {
    uint8_t n = 0;
    const int shown = cards_shown();
    for (int i = 0; i < shown; i++)
        if (chat_list.c[i].icon[0]) out[n++] = chat_list.c[i].icon;
    return n;
}

static void pin_visible_icons(void) {
    const char* keys[CHAT_MAX];
    icon_pin(keys, ui_v2_visible_icons(keys));
}

// Up to three cards fit. All other chats count toward "+N more".
static int cards_shown(void) {
    return chats_on ? (chat_list.n > 3 ? 3 : chat_list.n) : 0;
}

static void relayout(void) {
    if (!LP) return;
    const bool sheet_open = chats_on || notice_card.shown();
    showing = rows_on || sheet_open;
    if (!showing) mascot_header(14, 0);
    if (sheet_open || !rows_on) {
        detail = -1;
        if (detail_layer && !offline && !joining) show(detail_layer, false);
    }
    pin_visible_icons();
    if (!showing) {
        lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
        draw_header();
        return;
    }
    if (!sheet_open) {
        lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
        lv_obj_clear_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
        lv_obj_invalidate(rows_group);
        draw_header();
        return;
    }
    lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
    lv_obj_clear_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
    if (notice_card.shown()) {
        static_assert(CLAUDE_MARK_W == ICON_SIDE && CLAUDE_MARK_H == ICON_SIDE);
        Chat item{};
        strcpy(item.proj, "Claude");
        place_hero(cards[0], item, L.v2_chats, notice_card.text);
        draw_card_icon(cards[0], item, claude_mark_data);
        for (int i = 0; i < CHAT_MAX; ++i) show(cards[i].panel, i == 0);
        show(more_lbl, false);
        draw_header();
        return;
    }
    const int shown = cards_shown();
    const int total = chat_list.total > chat_list.n ? chat_list.total : chat_list.n;
    const int more = total - shown;   // waiting but not drawn
    // Everything under the header is the chats'.
    const LayoutRect& area = L.v2_chats;
    int size = 1;
    for (int i = 0; i < shown; i++) {
        while (size < 3 && layout_text_width(L.v2_fit[size], chat_list.c[i].title) > area.w - 2 * V2_PAD - 60)
            size++;
    }
    for (int i = 0; i < CHAT_MAX; i++) {
        if (i >= shown) {
            lv_obj_add_flag(cards[i].panel, LV_OBJ_FLAG_HIDDEN);
            continue;
        }
        if (shown == 1 && more == 0) {
            place_hero(cards[i], chat_list.c[i], area);
        } else {
            const LayoutRect r = { area.x, (int16_t)(area.y + i * L.v2_list_h), area.w, L.v2_list_h };
            place_list_row(cards[i], chat_list.c[i], r, i == 0, L.v2_fit[size]);
        }
        draw_card_icon(cards[i], chat_list.c[i]);
        lv_obj_clear_flag(cards[i].panel, LV_OBJ_FLAG_HIDDEN);
    }
    if (more > 0) {
        const int y = area.y + shown * L.v2_list_h;
        lv_obj_set_pos(more_lbl, area.x, y + (area.y + area.h - y - lh(FONT(18))) / 2);
        lv_obj_set_width(more_lbl, area.w);
        lv_label_set_text_fmt(more_lbl, "+%d more on your Mac", more);
        lv_obj_clear_flag(more_lbl, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(more_lbl, LV_OBJ_FLAG_HIDDEN);
    }
    draw_header();
}

// ---- Night clock -------------------------------------------------------------

static void colon_opa(void* obj, int32_t v) { lv_obj_set_style_opa((lv_obj_t*)obj, (lv_opa_t)v, 0); }

static void breathe(lv_obj_t* obj) {
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, obj);
    lv_anim_set_exec_cb(&a, colon_opa);
    lv_anim_set_values(&a, LV_OPA_COVER, 90);
    lv_anim_set_duration(&a, 1000);
    lv_anim_set_reverse_duration(&a, 1000);
    lv_anim_set_repeat_count(&a, LV_ANIM_REPEAT_INFINITE);
    lv_anim_start(&a);
}

static NightSize night_signals() {
    const auto mark = desk_mark(desk.state);
    const bool has_desk = night.quiet_signals && mark.title[0];
    const int n = night.quiet_signals && chats_on ? std::max(chat_list.total, chat_list.n) : 0;
    show(night_sig, has_desk || n);
    if (!has_desk && !n) return {};
    show(night_sig_desk_dot, has_desk);
    show(night_sig_desk, has_desk);
    show(night_sig_chat_dot, n);
    show(night_sig_chat, n);

    const auto* font = FONT(20);
    const int h = lh(font);
    int x = 0;
    // Keep each dot next to its word and ellipsize only the text.
    auto group = [&](lv_obj_t* indicator, int diameter, lv_obj_t* text, const char* s, int end) {
        lv_obj_set_pos(indicator, x, (h - diameter) / 2);
        x += diameter + 10;
        const int w = std::min<int>(layout_text_width(font, s), end - x);
        lv_obj_set_pos(text, x, 0);
        lv_obj_set_size(text, w, h);
        lv_label_set_text(text, s);
        x += w;
    };
    if (has_desk) {
        lv_obj_set_style_bg_color(night_sig_desk_dot, lv_color_hex(mark.rgb), 0);
        group(night_sig_desk_dot, 14, night_sig_desk, mark.title, n ? NIGHT_WIDTH / 2 : NIGHT_WIDTH);
    }
    if (n) {
        if (has_desk) x += 24;
        char chats[32];
        snprintf(chats, sizeof(chats), n == 1 ? "%d chat waiting" : "%d chats waiting", n);
        group(night_sig_chat_dot, 10, night_sig_chat, chats, NIGHT_WIDTH);
    }
    return {x, h};
}

static NightSize night_clock(const char* hour, const char* minutes, const char* ap) {
    const auto* font = L.v2_night_font;
    const int h = lh(font);
    // The large font reserves the descender of its full alphabet. The clock
    // contains only digits and capitals, so share that space above and below.
    const int inset = font->base_line / 2;
    int x = 0;
    auto part = [&](lv_obj_t* obj, const char* value) {
        lv_label_set_text(obj, value);
        lv_obj_set_pos(obj, x, inset);
        x += layout_text_width(font, value);
    };
    part(night_h, hour);
    part(night_colon, ":");
    part(night_m, minutes);
    show(night_ampm, *ap);
    if (*ap) {
        const auto* suffix = FONT(24);
        x += 6;
        lv_label_set_text(night_ampm, ap);
        lv_obj_set_pos(night_ampm, x, inset + h - font->base_line - lh(suffix) + suffix->base_line);
        x += layout_text_width(suffix, ap);
    }
    return {x, h};
}

// Reflow once per minute or on a visible row/overlay change. The weather
// callback draws in its own measured rectangle, including the common drift.
static void draw_night_time(bool force) {
    const int64_t now = night.epoch + (int64_t)((millis() - night_base_ms) / 1000);
    const int64_t local = now + (int64_t)night.utc_off_min * 60;
    const int minute = (int)(((local % 86400) + 86400) % 86400 / 60);
    if (!force && !night_dirty && minute == night_last_min) return;
    night_dirty = false;
    night_last_min = minute;
    char hm[6], ap[3], date[NIGHT_DATE_SIZE];
    night_format(now, night.utc_off_min, night.fmt, hm, ap, date);
    char* colon = strchr(hm, ':');
    if (!colon) return;
    *colon = '\0';
    const auto time = night_clock(hm, colon + 1, ap);
    const NightSize day{int(layout_text_width(FONT(24), date)), lh(FONT(24))};
    lv_label_set_text(night_date, date);
    const auto wx = weather_line_size();
    const auto sig = night_signals();
    int16_t dx, dy;
    night_drift((uint32_t)(now / 60), &dx, &dy);
    const auto stack = layout_night(time, day, wx, sig, dx, dy,
                                    toast_on && level_shown < 0, toast_on && level_shown >= 0);
    auto place = [&](lv_obj_t* row, NightSize size, int y) {
        show(row, size.h > 0);
        if (!size.h) return;
        lv_obj_set_size(row, size.w, size.h);
        lv_obj_set_pos(row, stack.center - size.w / 2, y);
    };
    place(night_row, time, stack.time);
    place(night_date, day, stack.date);
    place(night_weather, wx, stack.weather);
    place(night_sig, sig, stack.signals);
    if (wx.h) lv_obj_invalidate(night_weather);
}

// ---- Build -------------------------------------------------------------------

void ui_v2_build(lv_obj_t* scr, lv_obj_t* usage_group, const Layout& layout) {
    if (!layout.v2) return;
    LP = &layout;

    rows_group = bare(usage_group);
    lv_obj_set_pos(rows_group, 0, SHEET_TOP);
    lv_obj_set_size(rows_group, L.w, SHEET_HEIGHT);
    lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(rows_group, draw_tiles, LV_EVENT_DRAW_MAIN, nullptr);
    link_mark = bare(scr);
    lv_obj_set_size(link_mark, L.w, 72);
    lv_obj_add_event_cb(link_mark, draw_link, LV_EVENT_DRAW_MAIN, nullptr);
    show(link_mark, false);
    chats_group = bare(usage_group);
    lv_obj_set_size(chats_group, L.w, L.h);
    lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
    for (int i = 0; i < CHAT_MAX; i++) build_card(cards[i], chats_group);
    more_lbl = label(chats_group, FONT(24), THEME_DIM);
    lv_obj_set_style_text_align(more_lbl, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_add_flag(more_lbl, LV_OBJ_FLAG_HIDDEN);

    clock_lbl = label(scr, L.v2_clock_font, THEME_TEXT);
    lv_obj_set_pos(clock_lbl, L.v2_clock_x, L.v2_clock_y);
    ampm_lbl = label(scr, L.v2_ampm_font, THEME_DIM);
    pill = bare(scr);
    lv_obj_set_pos(pill, L.v2_pill_box.x, L.v2_pill_box.y);
    lv_obj_set_size(pill, L.v2_pill_box.w, L.v2_pill_box.h);
    lv_obj_add_event_cb(pill, draw_desk_indicator, LV_EVENT_DRAW_MAIN, nullptr);
    lv_obj_t* const header[] = { clock_lbl, ampm_lbl, pill };
    for (lv_obj_t* o : header) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

void ui_v2_build_overlays(lv_obj_t* scr) {
    if (!LP) return;
    // The night clock: everything else hidden behind it (one Clawd: he is
    // behind it too, so none shows).
    night_group = bare(scr);
    lv_obj_set_size(night_group, L.w, L.h);
    lv_obj_set_style_bg_color(night_group, lv_color_black(), 0);
    lv_obj_set_style_bg_opa(night_group, LV_OPA_COVER, 0);
    lv_obj_add_flag(night_group, LV_OBJ_FLAG_CLICKABLE);   // a tap lands here, not on the meters
    night_weather = bare(night_group);
    lv_obj_add_event_cb(night_weather, [](lv_event_t* e) {
        lv_area_t area;
        lv_obj_get_coords(night_weather, &area);
        wx_line(lv_event_get_layer(e), area.y1, area.x1 + lv_area_get_width(&area) / 2);
    }, LV_EVENT_DRAW_MAIN, nullptr);
    forecast_layer = bare(scr);
    lv_obj_set_size(forecast_layer, L.w, L.h);
    lv_obj_add_event_cb(forecast_layer, draw_forecast, LV_EVENT_DRAW_MAIN, nullptr);
    show(forecast_layer, false);
    night_row = bare(night_group);
    night_h = label(night_row, L.v2_night_font, V2_DARK_DIM);
    night_colon = label(night_row, L.v2_night_font, V2_DARK_DIM);
    night_m = label(night_row, L.v2_night_font, V2_DARK_DIM);
    night_ampm = label(night_row, FONT(24), V2_DARK_DIM);
    night_date = label(night_group, FONT(24), V2_DARK_DIM);
    night_sig = bare(night_group);
    night_sig_desk_dot = dot(night_sig, 14, V2_NIGHT_SIG);
    night_sig_desk = label(night_sig, FONT(20), V2_NIGHT_SIG);
    night_sig_chat_dot = dot(night_sig, 10, lv_color_hex(0xD97757));
    night_sig_chat = label(night_sig, FONT(20), V2_NIGHT_SIG);
    lv_label_set_long_mode(night_sig_desk, LV_LABEL_LONG_DOT);
    lv_label_set_long_mode(night_sig_chat, LV_LABEL_LONG_DOT);
    lv_obj_add_flag(night_group, LV_OBJ_FLAG_HIDDEN);

    detail_layer = bare(scr);
    lv_obj_set_size(detail_layer, 480, 480);
    lv_obj_add_event_cb(detail_layer, draw_detail, LV_EVENT_DRAW_MAIN, nullptr);
    show(detail_layer, false);
    toast = bare(scr);
    lv_obj_set_size(toast, 480, 72);
    lv_obj_add_event_cb(toast, draw_popup, LV_EVENT_DRAW_MAIN, nullptr);
    show(toast, false);

    // The Desk Status picker, over everything (the toast and the night clock
    // included) while it's up.
    picker = bare(lv_layer_top());
    lv_obj_set_pos(picker, 0, 0);
    lv_obj_set_size(picker, L.w, L.h);
    lv_obj_set_style_bg_color(picker, lv_color_black(), 0);
    lv_obj_set_style_bg_opa(picker, LV_OPA_COVER, 0);
    lv_obj_add_event_cb(picker, draw_picker, LV_EVENT_DRAW_MAIN, nullptr);
    lv_obj_add_flag(picker, LV_OBJ_FLAG_HIDDEN);
    mini_start_build(scr);
}

// ---- Public ------------------------------------------------------------------

void ui_v2_rows(const AccountList* list) {
    if (!LP) return;
    depth_home_changed();
    rows_on = list && list->n > 0;
    if (detail >= 0 &&
        (!rows_on || detail >= list->n || strcmp(row_list.e[detail].label, list->e[detail].label))) {
        detail = -1;
        if (!joining && !offline) show(detail_layer, false);
    }
    if (rows_on) row_list = *list;
    if (detail >= 0) lv_obj_invalidate(detail_layer);
    relayout();
}

void ui_v2_chats(const ChatList* list) {
    if (!LP) return;
    chats_on = list && list->n > 0;
    if (chats_on) {
        if (!night.on && toast_on && quota_pill != QuotaPill::None) {
            show(toast, false);
            toast_on = false;
        }
        notice_card.clear();
        chat_list = *list;
    }
    relayout();
    if (night.on) night_dirty = true;
}

void ui_v2_desk(const DeskState* d) {
    if (!LP) return;
    desk = d ? *d : DeskState{};
    if (d && !d->pending && !d->failed) last_confirmed = *d;
    draw_header();
    lv_obj_invalidate(pill);
    if (offline) lv_obj_invalidate(detail_layer);
    if (night.on) night_dirty = true;
}

void ui_v2_night(const NightCmd* n) {
    if (!LP || !night_group) return;
    if (!n || !n->on) {
        if (night.on) lv_anim_delete(night_colon, colon_opa);
        night.on = false;
        lv_obj_add_flag(night_group, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    const bool was = night.on;
    if (weather_open) close_forecast();
    night = *n;
    night_base_ms = millis();
    night_last_min = -1;
    lv_obj_move_foreground(night_group);
    if (toast) lv_obj_move_foreground(toast);
    lv_obj_clear_flag(night_group, LV_OBJ_FLAG_HIDDEN);
    if (!was) breathe(night_colon);
    draw_night_time(true);
}

bool ui_v2_night_on(void) { return night.on; }

void ui_v2_toast(const char* big, const char* small, int level) {
    if (!LP || !toast) return;
    level_shown = level;
    banner_dot = 0;
    quota_pill = QuotaPill::None;
    mascot_cover(false);
    toggle_icon = ToggleIcon::None;
    snprintf(banner, sizeof(banner), "%s%s%s", big, small && *small ? " " : "", small ? small : "");
    lv_obj_set_style_opa(toast, LV_OPA_COVER, 0);
    toast_on = true;
    // Depth can snapshot this change before the next tick.
    if (night.on && !offline) draw_night_time(true);
    toast_until = millis() + (level >= 0 ? 1500 : 2000);
    lv_obj_set_size(toast, 480, level >= 0 ? 480 : 72);
    // Reordering a hidden child normally invalidates its entire parent.
    // No sibling pixels change until we show and invalidate the toast itself.
    const bool hidden = lv_obj_has_flag(toast, LV_OBJ_FLAG_HIDDEN);
    lv_display_t* disp = lv_obj_get_display(toast);
    if (hidden) lv_display_enable_invalidation(disp, false);
    lv_obj_move_foreground(toast);
    if (hidden) lv_display_enable_invalidation(disp, true);
    show(toast, true);
    lv_obj_invalidate(toast);
}
void ui_v2_toggle(ToggleIcon icon, const char* name, bool enabled) {
    if (!LP || !toast || !startup_finished() || joining || picker_on || ota_ui_visible()) return;
    ui_v2_toast(name, nullptr);
    toggle_icon = icon;
    toggle_value = enabled;
    toast_until = millis() + 1500;
}

void ui_v2_picker(const char* state) {
    if (!LP || !picker) return;
    if (!state || !*state) {
        show(picker, false);
        picker_on = false;
        picker_state[0] = 0;
        return;
    }
    snprintf(picker_state, sizeof(picker_state), "%s", state);
    picker_started = millis();
    picker_left = DESK_PICK_MS;
    picker_on = true;
    lv_obj_move_foreground(picker);
    show(picker, true);
    lv_obj_invalidate(picker);
}
static void tick_picker(uint32_t now) {
    if (!picker_on) return;
    const uint32_t elapsed = now - picker_started;
    if (elapsed >= DESK_PICK_MS) {
        ui_v2_picker(nullptr);
        return;
    }
    const uint32_t next = DESK_PICK_MS - elapsed;
    if (desk_bar_pixels(next) != desk_bar_pixels(picker_left)) {
        const lv_area_t bar = {38, 372, 441, 381};
        lv_obj_invalidate_area(picker, &bar);
    }
    if ((next + 999) / 1000 != (picker_left + 999) / 1000) {
        const lv_area_t caption = {34, 390, 451, 424};
        lv_obj_invalidate_area(picker, &caption);
    }
    picker_left = next;
}
bool ui_v2_picker_on() {
    return picker_on;
}
void ui_v2_desk_saved(const char* state) {
    const auto mark = desk_mark(state);
    if (!mark.rgb) return;
    ui_v2_toast("Desk status:", mark.title);
    banner_dot = mark.rgb;
}
void ui_v2_transport(int t) {
    if (!LP || transport == t) return;
    transport = t;
    lv_obj_invalidate(link_mark);
}
void ui_v2_offline(bool on) {
    if (!LP || offline == on) return;
    offline = on;
    detail = -1;
    if (on) {
        lv_obj_move_foreground(detail_layer);
        last_offline_min = -1;
    }
    show(detail_layer, on || joining);
    lv_obj_invalidate(detail_layer);
}
void ui_v2_joining(const char* ssid) {
    if (!LP) return;
    join_failed = false;
    joining = ssid && *ssid;
    joining_at = millis();
    detail = -1;
    if (joining) {
        snprintf(network, sizeof(network), "%s", ssid);
        lv_obj_move_foreground(detail_layer);
    }
    show(detail_layer, joining || offline);
    lv_obj_invalidate(detail_layer);
}
void ui_v2_join_failed() {
    ui_v2_joining("failed");
    join_failed = true;
}
bool ui_v2_home_ready(){
    return LP && showing && startup_finished() && !joining && !offline && !night.on &&
           !ota_ui_visible() && !(toast_on && level_shown>=0);
}
bool ui_v2_desk_ready() {
    return LP && !joining && !ota_ui_visible() && !(toast_on && level_shown >= 0) &&
           (offline || night.on || ui_v2_home_ready());
}

bool ui_v2_desk_hit(int x, int y) {
    if (!ui_v2_desk_ready()) return false;
    if (offline) return last_confirmed.state[0] && y >= 338 && y <= 392 && x >= 172 && x <= 308;
    if (!night.on || !desk.state[0] || !night_sig_desk || !lv_obj_is_visible(night_sig_desk)) return false;
    lv_area_t bounds;
    lv_obj_get_coords(night_sig_desk, &bounds);
    return x >= bounds.x1 - 32 && x <= bounds.x2 + 6 && y >= bounds.y1 - 14 && y <= bounds.y2 + 14;
}

static bool trace_touch=false;
void ui_v2_trace(bool enabled){trace_touch=enabled;}
bool ui_v2_detail_tap(int x, int y) {
    if (weather_open) {
        close_forecast();
        return true;
    }
    if (!LP || !rows_on || row_list.n == 1 || chats_on || offline || joining) return false;
    if (detail >= 0) {
        detail = -1;
        show(detail_layer, false);
        return true;
    }
    const int hit=layout_tile_hit(x,y,row_list.n);
    if (trace_touch) Serial.printf("touch trace x=%d y=%d quadrant=%d tile=%d account=%s\n",
        x,y,int(imu_hal_rotation_quadrant()),hit,hit>=0?row_list.e[hit].label:"-");
    if (hit<0) return false;
    detail=hit;
    detail_at=millis();
    lv_obj_move_foreground(detail_layer);
    lv_obj_invalidate(detail_layer);
    show(detail_layer,true);
    return true;
}
void ui_v2_meter(bool used, int i, const char* name, const uint8_t* values, int n, int64_t reset) {
    if (!LP) return;
    used_mode = used;
    if (i == -1) {
        memset(graph_name, 0, sizeof(graph_name));
        memset(graph_count, 0, sizeof(graph_count));
        memset(reset_at, 0, sizeof(reset_at));
        memset(graph, 0, sizeof(graph));
    }
    if (i >= 0 && i < MA_MAX && name) {
        snprintf(graph_name[i], sizeof(graph_name[i]), "%s", name);
        graph_count[i] = n == 7 ? 7 : 0;
        if (n == 7) memcpy(graph[i], values, 7);
        reset_at[i] = reset;
    }
    lv_obj_invalidate(rows_group);
    if (detail >= 0) lv_obj_invalidate(detail_layer);
}
void ui_v2_question(const char* message) {
    if (message && *message) {
        if (!LP || chats_on || night.on || offline || joining || ota_ui_visible()) return;
        notice_card.defer(message, millis());
    } else if (notice_card.kind != BoardNotice::None) {
        notice_card.clear();
    } else return;
    relayout();
}

bool ui_v2_dismiss_question() {
    if (!notice_card.shown()) return false;
    ui_v2_question(nullptr);
    return true;
}

void ui_v2_quota(int i, bool back) {
    const bool clock = LP && night.on && !joining && !offline && !ota_ui_visible() &&
                       !(toast_on && level_shown >= 0);
    if ((!clock && (!ui_v2_home_ready() || chats_on)) || i < 0 || i >= row_list.n ||
        notice_card.kind != BoardNotice::None || picker_on) return;
    ui_v2_toast(row_list.e[i].label, back ? "is back" : "limit reached");
    quota_pill = back ? QuotaPill::Back : QuotaPill::Limit;
    toast_until = millis() + 4000;
}

bool ui_v2_capable(void) { return LP != nullptr; }
bool ui_v2_showing(void) { return showing; }
bool ui_v2_chats_visible(void) { return showing && (chats_on || notice_card.shown()) && !night.on; }

uint8_t ui_v2_visible_ids(char out[CHAT_MAX][CHAT_ID_LEN + 1]) {
    if (!ui_v2_chats_visible()) return 0;
    const int shown = cards_shown();
    for (int i = 0; i < shown; i++) strcpy(out[i], chat_list.c[i].id);
    return (uint8_t)shown;
}

void ui_v2_icon_evicted(const char* key) {
    // The slot is about to hold another icon: the card's initials, from its
    // own chat (the store still holds the old key until the callback returns).
    for (int i = 0; i < CHAT_MAX; i++) {
        Card& c = cards[i];
        if (c.icon_key[0] && !strcmp(c.icon_key, key)) {
            if (chats_on && i < chat_list.n) draw_card_badge(c, chat_list.c[i]);
            else { c.icon_key[0] = '\0'; lv_image_set_src(c.icon, nullptr); lv_obj_add_flag(c.icon, LV_OBJ_FLAG_HIDDEN); }
        }
    }
}

void ui_v2_apply_theme(void) {
    if (!LP) return;
    mini_start_repaint();
    lv_obj_set_style_text_color(clock_lbl, THEME_TEXT, 0);
    lv_obj_set_style_text_color(ampm_lbl, THEME_DIM, 0);
    lv_obj_invalidate(link_mark);
    for (Card& c : cards) {
        lv_obj_set_style_text_color(c.sub, THEME_DIM, 0);
        lv_obj_set_style_text_color(c.title, THEME_TEXT, 0);
    }
    lv_obj_set_style_text_color(more_lbl, THEME_DIM, 0);
    if (pill) lv_obj_invalidate(pill);
    if (showing) relayout();   // rows' % colours and the rest follow the data
}

void ui_v2_icons_changed(void) {
    if (!LP || !chats_on) return;
    const int shown = cards_shown();
    for (int i = 0; i < shown; i++) draw_card_icon(cards[i], chat_list.c[i]);
}

void ui_v2_tick(void) {
    if (!LP) return;
    const uint32_t now = millis();
    weather_step();
    bool measured = false;
    for (int i = 0; rows_on && i < row_list.n; ++i)
        measured |= row_list.e[i].weekly_pct >= 0 || row_list.e[i].session_pct >= 0;
    // Do not composite the startup fade over the brightness card.
    const bool overlay = night.on || offline || joining || picker_on || ota_ui_visible() ||
                         (toast_on && level_shown >= 0);
    mini_start_tick(now, transport != 0, measured || chats_on || notice_card.shown(), overlay);
    if ((night.on || offline || joining || ota_ui_visible()) && notice_card.kind != BoardNotice::None)
        ui_v2_question(nullptr);
    else if (notice_card.tick(now)) {
        if (notice_card.shown() && toast_on && quota_pill != QuotaPill::None) {
            show(toast, false);
            toast_on = false;
        }
        relayout();
    }
    if (detail >= 0 && now - detail_at >= 15000) {
        detail = -1;
        show(detail_layer, false);
    }
    if (joining && now - joining_at > (join_failed ? 7000u : 25000u)) ui_v2_joining(nullptr);
    if (offline) {
        int fmt = 24;
        int64_t wall = 0;
        if (transport != 1 && wifi_clock_valid()) wall = time(nullptr);
        else ui_clock_local(&wall, &fmt);
        const int minute = (int)(wall / 60);
        if (minute != last_offline_min) {
            last_offline_min = minute;
            lv_obj_invalidate(detail_layer);
        }
    }
    if (offline && !weather_open && !ota_ui_visible() && !picker_on && !toast_on &&
        (uint32_t)lv_obj_get_index(detail_layer) + 1 !=
            lv_obj_get_child_count(lv_obj_get_parent(detail_layer)))
        lv_obj_move_foreground(detail_layer);
    tick_picker(now);
    if (picker_on) {
        // Nothing may cover the picker (Clawd's sprites, the night clock).
        lv_obj_t* scr = lv_obj_get_parent(picker);
        if ((uint32_t)lv_obj_get_index(picker) != lv_obj_get_child_count(scr) - 1) lv_obj_move_foreground(picker);
    }
    if (toast_on && (int32_t)(millis() - toast_until) >= 0) {
        toast_on = false;
        if (night.on) night_dirty = true;
        mascot_cover(false);
        lv_obj_add_flag(toast, LV_OBJ_FLAG_HIDDEN);
    }
    if (night.on && !offline && !joining) {
        // Nothing drawn later (Clawd's sprites move themselves to the front)
        // may cover the clock; the toast stays over it.
        lv_obj_t* scr = lv_obj_get_parent(night_group);
        const uint32_t top = lv_obj_get_child_count(scr) - 1;
        const bool toast_top = toast && (uint32_t)lv_obj_get_index(toast) == top;
        const bool night_next = (uint32_t)lv_obj_get_index(night_group) == (toast_top ? top - 1 : top);
        if (!night_next && !picker_on && !weather_open) {
            lv_obj_move_foreground(night_group);
            if (toast) lv_obj_move_foreground(toast);
        }
        draw_night_time(false);
    } else if (showing) {
        draw_header();
    }
}

// A sheet can arrive straight from the clock or startup. Draw the tile
// group on its own for pull-down, without changing the active chat list.
bool ui_home_snapshot(uint16_t* dst) {
    if (!LP || !rows_on) return false;
    lv_draw_buf_t buf;
    lv_draw_buf_init(&buf, 480, SHEET_HEIGHT, LV_COLOR_FORMAT_RGB565, 960, dst + 480 * SHEET_TOP, 960 * SHEET_HEIGHT);
    const bool hidden = lv_obj_has_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
    if (hidden) show(rows_group, true);
    lv_obj_set_style_bg_opa(rows_group, LV_OPA_COVER, 0);
    lv_obj_set_style_bg_color(rows_group, THEME_BG, 0);
    capturing_home = true;
    const auto res = lv_snapshot_take_to_draw_buf(rows_group, LV_COLOR_FORMAT_RGB565, &buf);
    capturing_home = false;
    lv_obj_set_style_bg_opa(rows_group, LV_OPA_TRANSP, 0);
    if (hidden) show(rows_group, false);
    return res == LV_RESULT_OK;
}

#undef L

Scene ui_scene() {
    if (!LP || joining || picker_on || ota_ui_visible() || (toast_on && level_shown >= 0)) return Scene::Blocked;
    if (weather_open) return Scene::Detail;
    if (night.on || offline) return Scene::Clock;
    if (startup_visible()) return Scene::Start;
    if (chats_on || notice_card.shown()) return Scene::Chat;
    return detail >= 0 ? Scene::Detail : Scene::Home;
}
