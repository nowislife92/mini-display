#include "ui_v2.h"

#include <Arduino.h>
#include <stdio.h>
#include <string.h>

#include "icon_store.h"
#include "layout.h"
#include "theme.h"
#include "ui.h"

// The design's own colours (fixed: the owner's CodexBar-style bars, the
// soft clock and Desk Status), beside the theme's panels and text.
#define V2_CLOCK      lv_color_hex(0xC9C4B8)
#define V2_FILL       lv_color_hex(0xC87D62)
#define V2_TICK       lv_color_hex(0xF94B4A)
#define V2_NIGHT_TIME lv_color_hex(0xECECEC)
#define V2_NIGHT_DATE lv_color_hex(0xD2D2D2)
#define V2_NIGHT_SIG  lv_color_hex(0xB4B4B4)
#define V2_RESET      lv_color_hex(0xC4C4C4)   // a row's reset line
#define V2_OUT        lv_color_hex(0xF2A65A)   // "Out in ..." before the reset
#define V2_LIMIT      lv_color_hex(0xE5534B)   // "Limit reached"
#define V2_PAD        18      // text inset inside a row or card
#define V2_BAR_H      12      // the glance rows' bars
#define V2_TICK_W     3

static const Layout* LP = nullptr;   // ui.cpp's layout; nullptr: no v2 here
#define L (*LP)

// ---- Rows: one per account (name and % on one line, the reset and "Out in"
// under them, the bar last).
struct Row {
    lv_obj_t *panel, *name, *dot, *pct, *bar, *tick, *reset, *out;
    int16_t bar_x, bar_y, bar_w, bar_h;   // as placed (LVGL's coords lag until a layout pass)
    int16_t name_x, name_y, name_w;
};
static Row rows[MA_MAX];
static lv_obj_t* rows_group = nullptr;
static lv_obj_t* chats_group = nullptr;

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
static lv_obj_t* waiting_lbl = nullptr;
static lv_obj_t* pill = nullptr;

// ---- Overlays.
static lv_obj_t* night_group = nullptr;
static lv_obj_t* night_row = nullptr;
static lv_obj_t* night_h = nullptr;
static lv_obj_t* night_colon = nullptr;
static lv_obj_t* night_m = nullptr;
static lv_obj_t* night_date = nullptr;
static lv_obj_t* night_sig = nullptr;
static lv_obj_t* night_sig_desk_dot = nullptr;
static lv_obj_t* night_sig_desk = nullptr;
static lv_obj_t* night_sig_chat_dot = nullptr;
static lv_obj_t* night_sig_chat = nullptr;
static lv_obj_t* toast = nullptr;
static lv_obj_t* toast_big = nullptr;
static lv_obj_t* toast_small = nullptr;
static lv_obj_t* toast_steps[BRIGHT_LEVELS] = {};
static uint32_t  toast_until = 0;
static bool      toast_on = false;
static lv_obj_t* alert_panel = nullptr;
static lv_obj_t* alert_lbl = nullptr;
static bool      alert_on = false;
static lv_obj_t* picker = nullptr;
static lv_obj_t* picker_cap = nullptr;
static lv_obj_t* picker_word = nullptr;
static lv_obj_t* picker_track = nullptr;
static lv_obj_t* picker_bar = nullptr;
static bool      picker_on = false;
static bool      flash_on = false;        // the picker's card shown briefly (a press)
static uint32_t  flash_until = 0;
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
static char        clock_shown[16] = "";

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

static lv_obj_t* panel(lv_obj_t* parent, const LayoutRect& r) {
    lv_obj_t* p = bare(parent);
    lv_obj_set_pos(p, r.x, r.y);
    lv_obj_set_size(p, r.w, r.h);
    lv_obj_set_style_bg_color(p, THEME_PANEL, 0);
    lv_obj_set_style_bg_opa(p, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(p, 10, 0);
    return p;
}

static lv_obj_t* dot(lv_obj_t* parent, int size, lv_color_t c) {
    lv_obj_t* d = bare(parent);
    lv_obj_set_size(d, size, size);
    lv_obj_set_style_radius(d, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_color(d, c, 0);
    lv_obj_set_style_bg_opa(d, LV_OPA_COVER, 0);
    return d;
}

// ---- Rows --------------------------------------------------------------------

static void build_row(Row& r, lv_obj_t* parent) {
    // On black (an AMOLED's black is off): no card behind the row.
    r.panel = panel(parent, { 0, 0, 10, 10 });
    lv_obj_set_style_bg_opa(r.panel, LV_OPA_TRANSP, 0);
    // The % sits on the name's baseline; its taller line may start above the row.
    lv_obj_add_flag(r.panel, LV_OBJ_FLAG_OVERFLOW_VISIBLE);
    r.reset = label(r.panel, L.v2_ampm_font, V2_RESET);
    lv_obj_add_flag(r.reset, LV_OBJ_FLAG_HIDDEN);
    r.out = label(r.panel, L.v2_ampm_font, V2_OUT);
    lv_obj_set_style_text_align(r.out, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_add_flag(r.out, LV_OBJ_FLAG_HIDDEN);
    r.name = label(r.panel, L.v2_name_font, THEME_TEXT);
    lv_label_set_long_mode(r.name, LV_LABEL_LONG_DOT);
    r.dot = dot(r.panel, 10, THEME_ACCENT);
    lv_obj_add_flag(r.dot, LV_OBJ_FLAG_HIDDEN);
    r.pct = label(r.panel, L.v2_pct_font, THEME_TEXT);
    lv_obj_set_style_text_align(r.pct, LV_TEXT_ALIGN_RIGHT, 0);
    r.bar = lv_bar_create(r.panel);
    lv_obj_remove_style_all(r.bar);
    lv_bar_set_range(r.bar, 0, 100);
    lv_obj_set_style_bg_color(r.bar, THEME_BAR_BG, LV_PART_MAIN);
    lv_obj_set_style_bg_opa(r.bar, LV_OPA_COVER, LV_PART_MAIN);
    lv_obj_set_style_radius(r.bar, LV_RADIUS_CIRCLE, LV_PART_MAIN);
    lv_obj_set_style_bg_color(r.bar, V2_FILL, LV_PART_INDICATOR);
    lv_obj_set_style_bg_opa(r.bar, LV_OPA_COVER, LV_PART_INDICATOR);
    lv_obj_set_style_radius(r.bar, LV_RADIUS_CIRCLE, LV_PART_INDICATOR);
    lv_obj_add_flag(r.bar, LV_OBJ_FLAG_EVENT_BUBBLE);
    // The pace tick: red, with a sliver of the card's colour each side so it
    // reads over the fill and over the track alike.
    r.tick = bare(r.panel);
    lv_obj_set_style_bg_color(r.tick, V2_TICK, 0);
    lv_obj_set_style_bg_opa(r.tick, LV_OPA_COVER, 0);
    lv_obj_set_style_border_color(r.tick, lv_color_black(), 0);
    lv_obj_set_style_border_opa(r.tick, LV_OPA_COVER, 0);
    lv_obj_set_style_border_width(r.tick, 1, 0);
    lv_obj_set_style_border_side(r.tick, (lv_border_side_t)(LV_BORDER_SIDE_LEFT | LV_BORDER_SIDE_RIGHT), 0);
    lv_obj_add_flag(r.tick, LV_OBJ_FLAG_HIDDEN);
}

// Where a row's pieces go: one line for the name and its % (baselines
// together), the reset and "Out in ..." under them, the bar closing the row.
static void place_row(Row& r, const LayoutRect& rect, const lv_font_t* nf, const lv_font_t* pf) {
    lv_obj_set_pos(r.panel, rect.x, rect.y);
    lv_obj_set_size(r.panel, rect.w, rect.h);
    lv_obj_set_style_text_font(r.name, nf, 0);
    lv_obj_set_style_text_font(r.pct, pf, 0);
    const int inner = rect.w - 2 * V2_PAD;
    const int pct_w = layout_text_width(pf, "100%") + 4;
    const int meta_y = 46, meta_h = lh(L.v2_ampm_font);
    r.name_x = V2_PAD; r.name_y = 0; r.name_w = (int16_t)(inner - pct_w - 30);
    r.bar_x = V2_PAD; r.bar_y = 80;
    r.bar_w = (int16_t)inner; r.bar_h = V2_BAR_H;
    const int base = r.name_y + nf->line_height - nf->base_line;
    lv_obj_set_pos(r.pct, rect.w - V2_PAD - pct_w, base - (pf->line_height - pf->base_line));
    lv_obj_set_pos(r.reset, V2_PAD, meta_y);
    lv_obj_set_size(r.reset, inner / 2, meta_h);
    lv_obj_set_pos(r.out, V2_PAD + inner / 2, meta_y);
    lv_obj_set_size(r.out, inner - inner / 2, meta_h);
    lv_obj_set_size(r.name, r.name_w, lh(nf));
    lv_obj_set_pos(r.name, r.name_x, r.name_y);
    lv_obj_set_size(r.pct, pct_w, lh(pf));
    lv_obj_set_size(r.bar, r.bar_w, r.bar_h);
    lv_obj_set_pos(r.bar, r.bar_x, r.bar_y);
    lv_obj_set_size(r.tick, V2_TICK_W + 2, r.bar_h + 6);
}

static void draw_row(Row& r, const AccountEntry& a) {
    lv_label_set_text(r.name, a.label);
    if (a.in_use) {
        const lv_font_t* nf = lv_obj_get_style_text_font(r.name, LV_PART_MAIN);
        int tw = layout_text_width(nf, a.label);
        if (tw > r.name_w) tw = r.name_w;
        lv_obj_set_pos(r.dot, r.name_x + tw + 8, r.name_y + (lh(nf) - 10) / 2 + 2);
        lv_obj_clear_flag(r.dot, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(r.dot, LV_OBJ_FLAG_HIDDEN);
    }
    // Unread is "--", never 0 %.
    const bool known = a.weekly_pct >= 0;
    const int w = known ? (a.weekly_pct > 100 ? 100 : a.weekly_pct) : 0;
    lv_bar_set_value(r.bar, w, LV_ANIM_OFF);
    if (known) lv_label_set_text_fmt(r.pct, "%d%%", (int)a.weekly_pct);
    else       lv_label_set_text(r.pct, "--");
    lv_obj_set_style_text_color(r.pct, known ? THEME_TEXT : THEME_DIM, 0);
    if (known && a.expected_pct >= 0) {
        const int e = a.expected_pct > 100 ? 100 : a.expected_pct;
        const int bx = r.bar_x, bw = r.bar_w;
        int x = bx + bw * e / 100 - (V2_TICK_W + 2) / 2;
        if (x < bx) x = bx;
        if (x > bx + bw - V2_TICK_W - 2) x = bx + bw - V2_TICK_W - 2;
        lv_obj_set_pos(r.tick, x, r.bar_y - 3);
        lv_obj_clear_flag(r.tick, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(r.tick, LV_OBJ_FLAG_HIDDEN);
    }
    // When the week resets ("Resets 2d 11h").
    if (a.weekly_reset_mins >= 0) {
        const int m = a.weekly_reset_mins;
        if (m >= 24 * 60) lv_label_set_text_fmt(r.reset, "Resets %dd %dh", m / (24 * 60), (m / 60) % 24);
        else if (m >= 60) lv_label_set_text_fmt(r.reset, "Resets %dh %dm", m / 60, m % 60);
        else              lv_label_set_text_fmt(r.reset, "Resets %dm", m);
        lv_obj_clear_flag(r.reset, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(r.reset, LV_OBJ_FLAG_HIDDEN);
    }
    // CodexBar's "Out in": only when the week runs out before it resets.
    if (known && a.out_mins >= 0) {
        const int m = a.out_mins;
        if (m == 0)            lv_label_set_text(r.out, "Limit reached");
        else if (m >= 24 * 60) lv_label_set_text_fmt(r.out, "Out in %dd %dh", m / (24 * 60), (m / 60) % 24);
        else if (m >= 60)      lv_label_set_text_fmt(r.out, "Out in %dh", m / 60);
        else                   lv_label_set_text_fmt(r.out, "Out in %dm", m);
        lv_obj_set_style_text_color(r.out, m == 0 ? V2_LIMIT : V2_OUT, 0);
        lv_obj_clear_flag(r.out, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(r.out, LV_OBJ_FLAG_HIDDEN);
    }
    lv_obj_set_style_opa(r.panel, a.stale ? LV_OPA_60 : LV_OPA_COVER, 0);
}

static void draw_rows(Row* set, int count) {
    for (int i = 0; i < MA_MAX; i++) {
        if (i < count && rows_on && i < row_list.n) {
            draw_row(set[i], row_list.e[i]);
            lv_obj_clear_flag(set[i].panel, LV_OBJ_FLAG_HIDDEN);
        } else {
            lv_obj_add_flag(set[i].panel, LV_OBJ_FLAG_HIDDEN);
        }
    }
}

// ---- Chats ------------------------------------------------------------------
// Waiting chats take the whole screen: one is drawn big and centred (icon,
// who's asking, the chat's name); several are a plain list, hairlines
// between, four rows and a "+N more" line. Names shrink to fit rather than
// being cut.

#define V2_HERO_ICON 56   // the one chat's icon, the 36 px art scaled up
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
    c.sub = label(c.panel, L.v2_ampm_font, THEME_DIM);
    lv_label_set_long_mode(c.sub, LV_LABEL_LONG_DOT);
    c.title = label(c.panel, L.v2_title_font, THEME_TEXT);
    lv_label_set_long_mode(c.title, LV_LABEL_LONG_DOT);
    c.icon_key[0] = '\0';
}

// The largest of L.v2_fit[from..to) (descending) that fits `text` in `w` on
// one line; nullptr when none does.
static const lv_font_t* fit_one_line(const char* text, int w, int from, int to = V2_FIT_FONTS) {
    for (int i = from; i < to; i++)
        if (layout_text_width(L.v2_fit[i], text) <= w) return L.v2_fit[i];
    return nullptr;
}

static void icon_box(Card& c, int x, int y, int side) {
    lv_obj_set_size(c.icon, side, side);
    lv_obj_set_pos(c.icon, x, y);
    lv_obj_set_size(c.badge, side, side);
    lv_obj_set_pos(c.badge, x, y);
    lv_obj_set_style_radius(c.badge, side / 4, 0);
    lv_obj_set_style_text_font(c.badge_lbl, side > ICON_SIDE ? L.v2_ampm_font : L.v2_sub_font, 0);
}

static void card_text(Card& c, const Chat& ch) {
    char sub[CHAT_PROJ_MAX + CHAT_WS_MAX + 4];
    if (ch.ws[0]) snprintf(sub, sizeof(sub), "%s / %s", ch.proj, ch.ws);
    else          snprintf(sub, sizeof(sub), "%s", ch.proj);
    lv_label_set_text(c.sub, sub);
    lv_label_set_text(c.title, ch.title[0] ? ch.title : "Waiting");
}

// One chat: the icon, who's asking and the chat's name, centred as a block
// in the space under the header. The name takes 48 px if it fits, else 44 or
// 36 on one line, else two lines at 44 (or 36).
static void place_hero(Card& c, const Chat& ch, const LayoutRect& area) {
    lv_obj_set_pos(c.panel, area.x, area.y);
    lv_obj_set_size(c.panel, area.w, area.h);
    lv_obj_set_style_border_width(c.panel, 0, 0);
    card_text(c, ch);
    const char* title = lv_label_get_text(c.title);
    const int w = area.w - 2 * V2_PAD;
    const lv_font_t* sf = fit_one_line(lv_label_get_text(c.sub), w, 4);
    if (!sf) sf = L.v2_fit[V2_FIT_FONTS - 1];
    const lv_font_t* tf = fit_one_line(title, w, 0, 3);
    int title_h = tf ? lh(tf) : 0;
    if (!tf) {
        for (int i = 1; i < V2_FIT_FONTS && !tf; i++) {
            lv_point_t sz;
            lv_text_get_size(&sz, title, L.v2_fit[i], 0, 0, w, LV_TEXT_FLAG_NONE);
            if (sz.y <= 2 * lh(L.v2_fit[i])) { tf = L.v2_fit[i]; title_h = sz.y; }
        }
        if (!tf) { tf = L.v2_fit[V2_FIT_FONTS - 1]; title_h = 2 * lh(tf); }
    }
    lv_obj_set_style_text_font(c.sub, sf, 0);
    lv_obj_set_style_text_font(c.title, tf, 0);
    lv_obj_set_style_text_align(c.sub, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_align(c.title, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(c.title, LV_LABEL_LONG_WRAP);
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
static void place_list_row(Card& c, const Chat& ch, const LayoutRect& r, bool first) {
    lv_obj_set_pos(c.panel, r.x, r.y);
    lv_obj_set_size(c.panel, r.w, r.h);
    lv_obj_set_style_border_width(c.panel, first ? 0 : 1, 0);
    card_text(c, ch);
    const int icon_x = V2_PAD, text_x = icon_x + ICON_SIDE + 16;
    const int w = r.w - text_x - V2_PAD;
    const lv_font_t* sf = fit_one_line(lv_label_get_text(c.sub), w, 4);
    if (!sf) sf = L.v2_fit[V2_FIT_FONTS - 1];
    const lv_font_t* tf = fit_one_line(lv_label_get_text(c.title), w, 2);
    if (!tf) tf = L.v2_fit[V2_FIT_FONTS - 1];
    lv_obj_set_style_text_font(c.sub, sf, 0);
    lv_obj_set_style_text_font(c.title, tf, 0);
    lv_obj_set_style_text_align(c.sub, LV_TEXT_ALIGN_LEFT, 0);
    lv_obj_set_style_text_align(c.title, LV_TEXT_ALIGN_LEFT, 0);
    lv_label_set_long_mode(c.title, LV_LABEL_LONG_DOT);
    const int block = lh(sf) + lh(tf);
    const int top = (r.h - block) / 2;
    icon_box(c, icon_x, (r.h - ICON_SIDE) / 2, ICON_SIDE);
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
    lv_label_set_text(c.badge_lbl, ch.badge[0] ? ch.badge : "?");
    lv_obj_center(c.badge_lbl);
    lv_obj_clear_flag(c.badge, LV_OBJ_FLAG_HIDDEN);
}

// The project's icon when the board holds it, else its initials on its colour.
static void draw_card_icon(Card& c, const Chat& ch) {
    const uint8_t* data = ch.icon[0] ? icon_get(ch.icon) : nullptr;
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

// Desk Status colours, soft enough to sit on black as text and outline.
uint32_t desk_rgb(const char* state) {
    if (!strcmp(state, "here"))  return 0x5B8CFF;
    if (!strcmp(state, "phone")) return 0xF2C14E;
    if (!strcmp(state, "away"))  return 0xE5534B;
    return 0x8A8A8A;
}

static void draw_pill(void) {
    if (!pill) return;
    // Redrawn only when what it shows changes (the header ticks every pass).
    static DeskState drawn = {};
    static bool drawn_showing = false, drawn_once = false;
    if (drawn_once && drawn_showing == showing && !memcmp(&drawn, &desk, sizeof(desk))) return;
    drawn = desk;
    drawn_showing = showing;
    drawn_once = true;
    if (!showing || !desk.state[0]) {
        show(pill, false);
        return;
    }
    char up[6];
    size_t i = 0;
    for (; desk.state[i] && i < sizeof(up) - 1; i++) up[i] = (char)(desk.state[i] - 32);
    up[i] = '\0';
    lv_label_set_text(pill, up);
    lv_obj_set_style_border_color(pill, lv_color_hex(desk_rgb(desk.state)), 0);
    lv_obj_set_style_text_color(pill, lv_color_hex(desk_rgb(desk.state)), 0);
    // Pending: dimmed until the app confirms.
    lv_obj_set_style_opa(pill, desk.pending ? LV_OPA_50 : LV_OPA_COVER, 0);
    show(pill, true);
}

static void draw_header(void) {
    if (!clock_lbl) return;
    const bool waiting = showing && chats_on;
    if (waiting) {
        const int n = chat_list.total > chat_list.n ? chat_list.total : chat_list.n;
        static int shown_n = -1;
        if (n != shown_n || lv_obj_has_flag(waiting_lbl, LV_OBJ_FLAG_HIDDEN)) {
            shown_n = n;
            lv_label_set_text_fmt(waiting_lbl, n == 1 ? "%d CHAT WAITING" : "%d CHATS WAITING", n);
        }
        show(waiting_lbl, true);
    } else {
        show(waiting_lbl, false);
    }
    char hm[6] = "", ap[3] = "";
    const bool clock = showing && !waiting && ui_clock_text(hm, ap);
    if (clock) {
        char both[16];
        snprintf(both, sizeof(both), "%s %s", hm, ap);
        if (strcmp(both, clock_shown)) {
            strcpy(clock_shown, both);
            lv_label_set_text(clock_lbl, hm);
            lv_label_set_text(ampm_lbl, ap);
            const int x = L.v2_clock_x + layout_text_width(L.v2_clock_font, hm) + 6;
            // Baselines together: each label's top is its line height above
            // its baseline.
            const lv_font_t *cf = L.v2_clock_font, *af = L.v2_ampm_font;
            const int base = L.v2_clock_y + cf->line_height - cf->base_line;
            lv_obj_set_pos(ampm_lbl, x, base - (af->line_height - af->base_line));
        }
        show(clock_lbl, true);
        show(ampm_lbl, true);
    } else {
        clock_shown[0] = '\0';
        show(clock_lbl, false);
        show(ampm_lbl, false);
    }
    draw_pill();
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

// How many chats show: every entry held (up to four rows); any more waiting
// are the "+N more" line under them.
static int cards_shown(void) {
    return chats_on ? chat_list.n : 0;
}

static void relayout(void) {
    if (!LP) return;
    const bool now_showing = rows_on || chats_on;
    if (now_showing != showing) {
        showing = now_showing;
        ui_stock_cover(showing);
    }
    pin_visible_icons();
    if (!showing) {
        lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
        draw_header();
        return;
    }
    if (!chats_on) {
        lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
        lv_obj_clear_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
        draw_rows(rows, MA_MAX);
        draw_header();
        return;
    }
    lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
    lv_obj_clear_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
    const int shown = cards_shown();
    const int total = chat_list.total > chat_list.n ? chat_list.total : chat_list.n;
    const int more = total - shown;   // waiting but not drawn
    // Everything under the header is the chats'.
    const LayoutRect& area = L.v2_chats;
    for (int i = 0; i < CHAT_MAX; i++) {
        if (i >= shown) {
            lv_obj_add_flag(cards[i].panel, LV_OBJ_FLAG_HIDDEN);
            continue;
        }
        if (shown == 1 && more == 0) {
            place_hero(cards[i], chat_list.c[i], area);
        } else {
            const LayoutRect r = { area.x, (int16_t)(area.y + i * L.v2_list_h), area.w, L.v2_list_h };
            place_list_row(cards[i], chat_list.c[i], r, i == 0);
        }
        draw_card_icon(cards[i], chat_list.c[i]);
        lv_obj_clear_flag(cards[i].panel, LV_OBJ_FLAG_HIDDEN);
    }
    if (more > 0) {
        const int y = area.y + shown * L.v2_list_h;
        lv_obj_set_pos(more_lbl, area.x, y + (area.y + area.h - y - lh(L.v2_ampm_font)) / 2);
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

static void fade_in(lv_obj_t* obj) {
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, obj);
    lv_anim_set_exec_cb(&a, colon_opa);
    lv_anim_set_values(&a, LV_OPA_TRANSP, LV_OPA_COVER);
    lv_anim_set_duration(&a, 300);
    lv_anim_start(&a);
}

static void draw_night_signals(void) {
    if (!night_sig) return;
    if (!night.quiet_signals) {
        lv_obj_add_flag(night_sig, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    const bool has_desk = desk.state[0] != '\0';
    if (has_desk) {
        char word[8];
        snprintf(word, sizeof(word), "%c%s", desk.state[0] - 32, desk.state + 1);
        lv_label_set_text(night_sig_desk, word);
        lv_obj_set_style_bg_color(night_sig_desk_dot, lv_color_hex(desk_rgb(desk.state)), 0);
    }
    const int n = chats_on ? (chat_list.total > chat_list.n ? chat_list.total : chat_list.n) : 0;
    if (n > 0) lv_label_set_text_fmt(night_sig_chat, n == 1 ? "%d chat waiting" : "%d chats waiting", n);
    lv_obj_t* const desk_parts[] = { night_sig_desk_dot, night_sig_desk };
    lv_obj_t* const chat_parts[] = { night_sig_chat_dot, night_sig_chat };
    for (lv_obj_t* o : desk_parts) has_desk ? lv_obj_clear_flag(o, LV_OBJ_FLAG_HIDDEN) : lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    for (lv_obj_t* o : chat_parts) n > 0 ? lv_obj_clear_flag(o, LV_OBJ_FLAG_HIDDEN) : lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    if (has_desk || n > 0) lv_obj_clear_flag(night_sig, LV_OBJ_FLAG_HIDDEN);
    else                   lv_obj_add_flag(night_sig, LV_OBJ_FLAG_HIDDEN);
}

// The time now, the minute's text, and the drift, once a minute.
static void draw_night_time(bool force) {
    const int64_t now = night.epoch + (int64_t)((millis() - night_base_ms) / 1000);
    const int64_t local = now + (int64_t)night.utc_off_min * 60;
    const int minute = (int)(((local % 86400) + 86400) % 86400 / 60);
    if (!force && minute == night_last_min) return;
    const bool changed = night_last_min >= 0 && minute != night_last_min;
    night_last_min = minute;
    char hm[6], ap[3], date[12];
    night_format(now, night.utc_off_min, night.fmt, hm, ap, date);
    char* colon = strchr(hm, ':');
    if (!colon) return;
    *colon = '\0';
    lv_label_set_text(night_h, hm);
    lv_label_set_text(night_m, colon + 1);
    lv_label_set_text(night_date, date);
    if (changed) fade_in(night_m);
    int16_t dx, dy;
    night_drift((uint32_t)(now / 60), &dx, &dy);
    lv_obj_align(night_row, LV_ALIGN_TOP_MID, dx, L.v2_night_y + dy);
    lv_obj_align(night_date, LV_ALIGN_TOP_MID, dx, L.v2_night_y + lh(L.v2_night_font) + dy);
    draw_night_signals();
}

// ---- Build -------------------------------------------------------------------

void ui_v2_build(lv_obj_t* scr, lv_obj_t* usage_group, const Layout& layout) {
    if (!layout.v2) return;
    LP = &layout;

    rows_group = bare(usage_group);
    lv_obj_set_size(rows_group, L.w, L.h);
    lv_obj_add_flag(rows_group, LV_OBJ_FLAG_HIDDEN);
    for (int i = 0; i < MA_MAX; i++) {
        build_row(rows[i], rows_group);
        place_row(rows[i], L.v2_row[i], L.v2_name_font, L.v2_pct_font);
    }

    chats_group = bare(usage_group);
    lv_obj_set_size(chats_group, L.w, L.h);
    lv_obj_add_flag(chats_group, LV_OBJ_FLAG_HIDDEN);
    for (int i = 0; i < CHAT_MAX; i++) build_card(cards[i], chats_group);
    more_lbl = label(chats_group, L.v2_ampm_font, THEME_DIM);
    lv_obj_set_style_text_align(more_lbl, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_add_flag(more_lbl, LV_OBJ_FLAG_HIDDEN);

    clock_lbl = label(scr, L.v2_clock_font, V2_CLOCK);
    lv_obj_set_pos(clock_lbl, L.v2_clock_x, L.v2_clock_y);
    ampm_lbl = label(scr, L.v2_ampm_font, V2_CLOCK);
    lv_obj_set_style_opa(ampm_lbl, LV_OPA_80, 0);
    waiting_lbl = label(scr, L.v2_ampm_font, THEME_ACCENT);
    lv_obj_set_pos(waiting_lbl, L.v2_waiting_x, (L.v2_row[0].y - 8 - lh(L.v2_ampm_font)) / 2);
    pill = label(scr, L.v2_pill_font, lv_color_white());
    lv_obj_set_pos(pill, L.v2_pill_box.x, L.v2_pill_box.y);
    lv_obj_set_size(pill, L.v2_pill_box.w, L.v2_pill_box.h);
    lv_obj_set_style_text_align(pill, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_pad_top(pill, (L.v2_pill_box.h - lh(L.v2_pill_font)) / 2, 0);
    lv_obj_set_style_bg_opa(pill, LV_OPA_TRANSP, 0);
    lv_obj_set_style_border_width(pill, 2, 0);
    lv_obj_set_style_border_opa(pill, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(pill, LV_RADIUS_CIRCLE, 0);
    lv_obj_t* const header[] = { clock_lbl, ampm_lbl, waiting_lbl, pill };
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
    night_row = bare(night_group);
    lv_obj_set_size(night_row, LV_SIZE_CONTENT, LV_SIZE_CONTENT);
    lv_obj_set_flex_flow(night_row, LV_FLEX_FLOW_ROW);
    night_h = label(night_row, L.v2_night_font, V2_NIGHT_TIME);
    night_colon = label(night_row, L.v2_night_font, V2_NIGHT_TIME);
    lv_label_set_text(night_colon, ":");
    night_m = label(night_row, L.v2_night_font, V2_NIGHT_TIME);
    night_date = label(night_group, L.v2_ampm_font, V2_NIGHT_DATE);
    lv_obj_set_style_text_letter_space(night_date, 3, 0);
    night_sig = bare(night_group);
    lv_obj_set_size(night_sig, LV_SIZE_CONTENT, LV_SIZE_CONTENT);
    lv_obj_set_flex_flow(night_sig, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(night_sig, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(night_sig, 8, 0);
    night_sig_desk_dot = dot(night_sig, 10, V2_NIGHT_SIG);
    night_sig_desk = label(night_sig, L.v2_sub_font, V2_NIGHT_SIG);
    lv_obj_set_style_pad_right(night_sig_desk, 14, 0);
    night_sig_chat_dot = dot(night_sig, 10, THEME_ACCENT);
    night_sig_chat = label(night_sig, L.v2_sub_font, V2_NIGHT_SIG);
    lv_obj_align(night_sig, LV_ALIGN_BOTTOM_MID, 0, -34);
    lv_obj_add_flag(night_group, LV_OBJ_FLAG_HIDDEN);

    // The toast, over the night clock too.
    const LayoutRect& t = L.v2_toast;
    toast = bare(scr);
    lv_obj_set_pos(toast, t.x, t.y);
    lv_obj_set_size(toast, t.w, t.h);
    lv_obj_set_style_bg_color(toast, lv_color_black(), 0);
    lv_obj_set_style_bg_opa(toast, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(toast, 14, 0);
    lv_obj_set_style_border_color(toast, THEME_DIM, 0);
    lv_obj_set_style_border_width(toast, 1, 0);
    lv_obj_set_style_border_opa(toast, LV_OPA_50, 0);
    toast_big = label(toast, L.v2_title_font, THEME_TEXT);
    toast_small = label(toast, L.v2_sub_font, THEME_DIM);
    for (int i = 0; i < BRIGHT_LEVELS; i++) {
        toast_steps[i] = bare(toast);
        lv_obj_set_size(toast_steps[i], 24, 10);
        lv_obj_set_style_radius(toast_steps[i], 5, 0);
        lv_obj_set_style_bg_opa(toast_steps[i], LV_OPA_COVER, 0);
    }
    lv_obj_add_flag(toast, LV_OBJ_FLAG_HIDDEN);

    // A Claude Code question no chat card shows: a banner over the header.
    alert_panel = bare(scr);
    lv_obj_set_pos(alert_panel, L.v2_row[0].x, 6);
    lv_obj_set_size(alert_panel, L.v2_row[0].w, L.v2_row[0].y - 12);
    lv_obj_set_style_bg_color(alert_panel, lv_color_mix(THEME_ACCENT, THEME_PANEL, 40), 0);
    lv_obj_set_style_bg_opa(alert_panel, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(alert_panel, 14, 0);
    lv_obj_set_style_border_color(alert_panel, THEME_ACCENT, 0);
    lv_obj_set_style_border_width(alert_panel, 2, 0);
    lv_obj_set_style_pad_hor(alert_panel, 16, 0);
    alert_lbl = label(alert_panel, L.v2_sub_font, THEME_TEXT);
    lv_label_set_long_mode(alert_lbl, LV_LABEL_LONG_DOT);
    lv_obj_set_width(alert_lbl, L.v2_row[0].w - 36);
    lv_obj_align(alert_lbl, LV_ALIGN_LEFT_MID, 0, 0);
    lv_obj_add_flag(alert_panel, LV_OBJ_FLAG_HIDDEN);

    // The Desk Status picker, over everything (the toast and the night clock
    // included) while it's up.
    picker = bare(scr);
    lv_obj_set_pos(picker, 0, 0);
    lv_obj_set_size(picker, L.w, L.h);
    lv_obj_set_style_bg_color(picker, lv_color_black(), 0);
    lv_obj_set_style_bg_opa(picker, LV_OPA_COVER, 0);
    picker_cap = label(picker, L.v2_sub_font, V2_RESET);
    lv_label_set_text(picker_cap, "DESK STATUS");
    lv_obj_set_style_text_letter_space(picker_cap, 3, 0);
    picker_word = label(picker, L.v2_picker_font, lv_color_white());
    picker_track = bare(picker);
    lv_obj_set_style_bg_opa(picker_track, LV_OPA_20, 0);
    picker_bar = bare(picker);
    lv_obj_set_style_bg_opa(picker_bar, LV_OPA_COVER, 0);
    lv_obj_add_flag(picker, LV_OBJ_FLAG_HIDDEN);
}

// ---- Public ------------------------------------------------------------------

void ui_v2_rows(const AccountList* list) {
    if (!LP) return;
    rows_on = list && list->n > 0;
    if (rows_on) row_list = *list;
    relayout();
}

void ui_v2_chats(const ChatList* list) {
    if (!LP) return;
    chats_on = list && list->n > 0;
    if (chats_on) chat_list = *list;
    relayout();
    if (ui_v2_night_on()) draw_night_signals();
}

void ui_v2_desk(const DeskState* d) {
    if (!LP) return;
    desk = d ? *d : DeskState{};
    draw_pill();
    if (ui_v2_night_on()) draw_night_signals();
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

void ui_v2_toast(const char* big, const char* small, uint32_t rgb, int level) {
    if (!LP || !toast) return;
    lv_label_set_text(toast_big, big);
    lv_obj_set_style_text_color(toast_big, lv_color_hex(rgb), 0);
    const LayoutRect& t = L.v2_toast;
    const int big_h = lh(L.v2_title_font), small_h = level >= 0 ? 10 : lh(L.v2_sub_font);
    const int top = (t.h - 2 - big_h - 6 - small_h) / 2;
    lv_obj_align(toast_big, LV_ALIGN_TOP_MID, 0, top);
    if (level >= 0) {
        lv_obj_add_flag(toast_small, LV_OBJ_FLAG_HIDDEN);
        const int total = BRIGHT_LEVELS * 24 + (BRIGHT_LEVELS - 1) * 6;
        for (int i = 0; i < BRIGHT_LEVELS; i++) {
            lv_obj_set_pos(toast_steps[i], (t.w - 2 - total) / 2 + i * 30, top + big_h + 6);
            lv_obj_set_style_bg_color(toast_steps[i], i <= level ? lv_color_hex(rgb) : THEME_BAR_BG, 0);
            lv_obj_clear_flag(toast_steps[i], LV_OBJ_FLAG_HIDDEN);
        }
    } else {
        for (lv_obj_t* s : toast_steps) lv_obj_add_flag(s, LV_OBJ_FLAG_HIDDEN);
        lv_label_set_text(toast_small, small ? small : "");
        lv_obj_align(toast_small, LV_ALIGN_TOP_MID, 0, top + big_h + 6);
        lv_obj_clear_flag(toast_small, LV_OBJ_FLAG_HIDDEN);
    }
    lv_obj_move_foreground(toast);
    lv_obj_clear_flag(toast, LV_OBJ_FLAG_HIDDEN);
    toast_on = true;
    toast_until = millis() + TOAST_MS;
}

void ui_v2_picker(const char* state, uint32_t left_ms, uint32_t total_ms) {
    if (!LP || !picker) return;
    if (!state || !state[0]) {
        if (picker_on) lv_obj_add_flag(picker, LV_OBJ_FLAG_HIDDEN);
        picker_on = false;
        flash_on = false;
        picker_state[0] = 0;
        return;
    }
    if (flash_on && total_ms) {
        // The picker proper takes over from a press's card.
        flash_on = false;
        picker_state[0] = 0;
    }
    if (!flash_on) lv_label_set_text(picker_cap, "DESK STATUS");
    const int bar_h = 14, inset = 28;
    if (!picker_on || strcmp(picker_state, state) != 0) {
        snprintf(picker_state, sizeof(picker_state), "%s", state);
        // On black: the word, its bar and track in the state's colour.
        const lv_color_t ink = lv_color_hex(desk_rgb(state));
        char word[8];
        snprintf(word, sizeof(word), "%c%s", state[0] - 32, state + 1);
        lv_label_set_text(picker_word, word);
        lv_obj_set_style_text_color(picker_word, ink, 0);
        lv_obj_align(picker_word, LV_ALIGN_CENTER, 0, 6);
        lv_obj_align_to(picker_cap, picker_word, LV_ALIGN_OUT_TOP_MID, 0, -10);
        lv_obj_set_style_bg_color(picker_track, ink, 0);
        lv_obj_set_style_bg_color(picker_bar, ink, 0);
        lv_obj_set_style_radius(picker_track, bar_h / 2, 0);
        lv_obj_set_style_radius(picker_bar, bar_h / 2, 0);
        lv_obj_set_pos(picker_track, inset, L.h - inset - bar_h);
        lv_obj_set_size(picker_track, L.w - 2 * inset, bar_h);
    }
    if (!picker_on) {
        lv_obj_move_foreground(picker);
        lv_obj_clear_flag(picker, LV_OBJ_FLAG_HIDDEN);
        picker_on = true;
    }
    // No countdown (a press's card): no bar.
    if (!total_ms) {
        lv_obj_add_flag(picker_track, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(picker_bar, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    lv_obj_clear_flag(picker_track, LV_OBJ_FLAG_HIDDEN);
    lv_obj_clear_flag(picker_bar, LV_OBJ_FLAG_HIDDEN);
    // The bar shrinks toward the middle as the time runs out.
    const int full = L.w - 2 * inset;
    const int w = total_ms ? (int)((uint64_t)full * left_ms / total_ms) : 0;
    lv_obj_set_pos(picker_bar, inset + (full - w) / 2, L.h - inset - bar_h);
    lv_obj_set_size(picker_bar, w > bar_h ? w : bar_h, bar_h);
    lv_obj_set_style_bg_opa(picker_bar, w > 0 ? LV_OPA_COVER : LV_OPA_TRANSP, 0);
}

bool ui_v2_picker_on(void) { return picker_on && !flash_on; }

void ui_v2_desk_flash(const char* state, const char* caption) {
    if (!LP || !picker || !state || !state[0]) return;
    flash_on = true;
    picker_state[0] = 0;   // redraw in this state's colours
    ui_v2_picker(state, 0, 0);
    lv_label_set_text(picker_cap, caption ? caption : "");
    lv_obj_align_to(picker_cap, picker_word, LV_ALIGN_OUT_TOP_MID, 0, -10);
    flash_until = millis() + TOAST_MS;
}

void ui_v2_alert(const char* message) {
    if (!LP || !alert_panel) return;
    if (!message || !message[0]) {
        alert_on = false;
        lv_obj_add_flag(alert_panel, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    char text[96];
    snprintf(text, sizeof(text), "Claude needs you: %s", message);
    lv_label_set_text(alert_lbl, text);
    lv_obj_move_foreground(alert_panel);
    if (picker_on) lv_obj_move_foreground(picker);
    lv_obj_clear_flag(alert_panel, LV_OBJ_FLAG_HIDDEN);
    alert_on = true;
}

bool ui_v2_alert_on(void) { return alert_on; }

bool ui_v2_capable(void) { return LP != nullptr; }
bool ui_v2_showing(void) { return showing; }
bool ui_v2_chats_visible(void) { return showing && chats_on && !night.on; }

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
    for (Row& r : rows) {
        lv_obj_set_style_bg_color(r.panel, THEME_PANEL, 0);
        lv_obj_set_style_text_color(r.name, THEME_TEXT, 0);
        lv_obj_set_style_bg_color(r.dot, THEME_ACCENT, 0);
        lv_obj_set_style_bg_color(r.bar, THEME_BAR_BG, LV_PART_MAIN);
        lv_obj_set_style_border_color(r.tick, lv_color_black(), 0);
    }
    for (Card& c : cards) {
        lv_obj_set_style_text_color(c.sub, THEME_DIM, 0);
        lv_obj_set_style_text_color(c.title, THEME_TEXT, 0);
    }
    lv_obj_set_style_text_color(more_lbl, THEME_DIM, 0);
    lv_obj_set_style_text_color(waiting_lbl, THEME_ACCENT, 0);
    if (toast) {
        lv_obj_set_style_bg_color(toast, THEME_PANEL, 0);
        lv_obj_set_style_border_color(toast, THEME_DIM, 0);
        lv_obj_set_style_text_color(toast_small, THEME_DIM, 0);
    }
    if (night_sig_chat_dot) lv_obj_set_style_bg_color(night_sig_chat_dot, THEME_ACCENT, 0);
    if (showing) relayout();   // rows' % colours and the rest follow the data
}

void ui_v2_icons_changed(void) {
    if (!LP || !chats_on) return;
    const int shown = cards_shown();
    for (int i = 0; i < shown; i++) draw_card_icon(cards[i], chat_list.c[i]);
}

void ui_v2_tick(void) {
    if (!LP) return;
    // A chat card now carries the question (or the clock is up): the banner goes.
    if (alert_on && (ui_v2_chats_visible() || night.on || !showing)) ui_v2_alert(nullptr);
    if (flash_on && (int32_t)(millis() - flash_until) >= 0) ui_v2_picker(nullptr, 0, 0);
    if (picker_on) {
        // Nothing may cover the picker (Clawd's sprites, the night clock).
        lv_obj_t* scr = lv_obj_get_parent(picker);
        if ((uint32_t)lv_obj_get_index(picker) != lv_obj_get_child_count(scr) - 1) lv_obj_move_foreground(picker);
    }
    if (toast_on && (int32_t)(millis() - toast_until) >= 0) {
        toast_on = false;
        lv_obj_add_flag(toast, LV_OBJ_FLAG_HIDDEN);
    }
    if (night.on) {
        // Nothing drawn later (Clawd's sprites move themselves to the front)
        // may cover the clock; the toast stays over it.
        lv_obj_t* scr = lv_obj_get_parent(night_group);
        const uint32_t top = lv_obj_get_child_count(scr) - 1;
        const bool toast_top = toast && (uint32_t)lv_obj_get_index(toast) == top;
        const bool night_next = (uint32_t)lv_obj_get_index(night_group) == (toast_top ? top - 1 : top);
        if (!night_next && !picker_on) {
            lv_obj_move_foreground(night_group);
            if (toast) lv_obj_move_foreground(toast);
        }
        draw_night_time(false);
    } else if (showing && !chats_on) {
        draw_header();
    }
}

#undef L
