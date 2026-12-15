// layout_compute() on every supported panel shape, measured with the real
// fonts (fonts.c): everything stays on the glass, nothing overlaps, every
// string the meters can show fits its slot, and the boards on main keep the
// exact layout they were tuned with.
#include <unity.h>
#include <stdio.h>
#include <math.h>
#include <initializer_list>
#include "../../src/layout.cpp"
#include "reset_time.h"

struct Panel { const char* name; int16_t w, h; bool round; };

// Every supported shape: the boards on main, then the open ports' panels.
static const Panel PANELS[] = {
    { "AMOLED-2.16 / LCD-4",  480, 480, false },
    { "AMOLED-1.8",           368, 448, false },
    { "AMOLED-2.06",          410, 502, false },
    { "LCD-1.54",             240, 240, false },
    { "CYD / M5Stack FIRE",   320, 240, false },
    { "CYD portrait / LCD-2", 240, 320, false },
    { "LilyGO T4-S3",         450, 600, false },
    { "T4-S3 landscape",      600, 450, false },
    { "T-Display S3",         170, 320, false },
    { "LCD-1.47",             320, 172, false },
    { "T-Display S3 landscape", 320, 170, false },
    { "320x200 strip",        320, 200, false },
    { "M5StickS3",            135, 240, false },
    { "AMOLED-1.32 / 1.43 / 1.75C / 1.75", 466, 466, true },
    { "LCD-2.1 / 2.8C",       480, 480, true  },
    { "ePaper 1.54",          200, 200, false },
    { "LCD-1.83",             240, 284, false },
    { "LCD-3.5-C",            320, 480, false },
    { "Xingzhi Cube",         284, 240, false },
};

struct Box { int x, y, w, h; };

static char where[160];
static const Panel* P;
static Layout L;

static void fail(const char* what, Box b) {
    snprintf(where, sizeof(where), "%s %dx%d%s: %s (%d,%d %dx%d)", P->name, P->w, P->h,
             P->round ? " round" : "", what, b.x, b.y, b.w, b.h);
    TEST_FAIL_MESSAGE(where);
}

static bool on_glass(int x, int y) {
    if (x < 0 || y < 0 || x > P->w || y > P->h) return false;
    if (!P->round) return true;
    const float r = (P->w < P->h ? P->w : P->h) / 2.0f;
    const float dx = x - P->w / 2.0f, dy = y - P->h / 2.0f;
    return dx * dx + dy * dy <= r * r + 0.5f;
}

// The box is on the glass (a round panel: all four corners, `round_r` in
// from a rounded box's corners).
static void check_on_glass(const char* what, Box b, int round_r = 0) {
    const int c = round_r - (int)(round_r / 1.41421f);
    if (!on_glass(b.x + c, b.y + c) || !on_glass(b.x + b.w - c, b.y + c) ||
        !on_glass(b.x + c, b.y + b.h - c) || !on_glass(b.x + b.w - c, b.y + b.h - c))
        fail(what, b);
}

static bool overlap(Box a, Box b) {
    return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

static void check_apart(const char* what, Box a, Box b) {
    if (overlap(a, b)) {
        snprintf(where, sizeof(where), "%s: (%d,%d %dx%d) vs (%d,%d %dx%d)", what,
                 a.x, a.y, a.w, a.h, b.x, b.y, b.w, b.h);
        fail(where, a);
    }
}

static int text_w(const lv_font_t* f, const char* s) { return layout_text_width(f, s); }
static int reset_w(const char* s, void*) { return layout_text_width(L.reset_font, s); }
// The mode a reset line of that form is drawn in on both cards, as ui.cpp asks.
static ResetTimeMode reset_shown(ResetTimeMode mode, int clock_fmt, bool day) {
    const int w = (L.card[1].w > 0 && L.card[1].w < L.card[0].w ? L.card[1].w : L.card[0].w) - 2 * L.pad_x;
    return reset_time_shown(mode, clock_fmt, day, reset_w, nullptr, w);
}
static const char* mode_name(ResetTimeMode m) {
    return m == RESET_TIME_BOTH ? "both" : m == RESET_TIME_TIME ? "time" : "countdown";
}
// Ink height of a line of digits or capitals: the line box minus the descender.
static int ink_h(const lv_font_t* f) { return f->line_height - f->base_line; }

static Box logo_art() {
    const int art_h = L.small_icons ? 32 : 48;   // clawd_still.h
    return { L.logo_x, L.logo_y + (logo_slot(L) - art_h) / 2, logo_w(L), art_h };
}
static Box battery() { return { L.batt_x, L.batt_y, batt_w(L), batt_w(L) }; }
static Box card(int i) { return { L.card[i].x, L.card[i].y, L.card[i].w, L.card[i].h }; }
static Box status_box(const char* text) {
    const int w = text_w(L.status_font, text), lh = line_h(L.status_font);
    return { (P->w - w) / 2, P->h + L.status_y - lh, w, lh };
}

// Clock strings for one format: every time of day, and "Usage" with the
// 24-hour clock.
static void each_title(bool h12, void (*fn)(const char*)) {
    char buf[12];
    for (int h = 0; h < 24; h++)
        for (int m = 0; m < 60; m++) {
            if (h12) snprintf(buf, sizeof(buf), "%d:%02d %s", h % 12 ? h % 12 : 12, m, h < 12 ? "AM" : "PM");
            else     snprintf(buf, sizeof(buf), "%02d:%02d", h, m);
            fn(buf);
        }
    if (!h12) fn("Usage");
}

static int title_fmt;
static void check_title(const char* text) {
    const lv_font_t* f = L.title_font[title_fmt];
    const int w = text_w(f, text);
    const Box t = { L.title_cx - w / 2, L.title_y[title_fmt], w, line_h(f) };
    check_on_glass("title", t);
    check_apart("title vs corner Clawd", t, logo_art());
    check_apart("title vs battery", t, battery());
}

static void check_resets_card(void);

static Box multi(int i) { return { L.multi[i].x, L.multi[i].y, L.multi[i].w, L.multi[i].h }; }

// The four account cards (ui_multi.cpp), where the panel has room for them:
// on the glass, apart, clear of the header, inside the space the two usage
// cards take, and every row's text fits.
static void check_multi() {
    if (!L.multi_ok) return;
    for (int i = 0; i < MA_MAX; i++) {
        check_on_glass("account card", multi(i), 8);
        check_apart("account card vs corner Clawd", multi(i), logo_art());
        check_apart("account card vs battery", multi(i), battery());
        if (i) check_apart("account cards", multi(i - 1), multi(i));
        if (L.multi[i].y < L.card[0].y || L.multi[i].y + L.multi[i].h > L.card[1].y + L.card[1].h)
            fail("account card outside the cards' space", multi(i));
        for (title_fmt = 0; title_fmt < 2; title_fmt++) {
            const lv_font_t* f = L.title_font[title_fmt];
            if (f) check_apart("account card vs title", multi(i), { 0, L.title_y[title_fmt], P->w, ink_h(f) });
        }
    }
    const int inner_w = L.multi[0].w - 2 * L.multi_pad_x, inner_h = L.multi[0].h - 2 * L.multi_pad_y;
    if (L.multi_label_w + L.multi_pct_w + 2 * MULTI_GAP + 40 > inner_w) fail("account row: no room for the bar", multi(0));
    if (text_w(L.multi_pct_font, "100%") > L.multi_pct_w) fail("account row: percentage", multi(0));
    if (L.multi_reset_y < line_h(L.multi_label_font) || L.multi_reset_y < line_h(L.multi_pct_font))
        fail("account row: reset line vs top row", multi(0));
    if (L.multi_reset_y + ink_h(L.multi_reset_font) > inner_h) fail("account row: reset line vs card bottom", multi(0));
    for (const char* s : RESET_TEXT_WIDEST)
        if (text_w(L.multi_reset_font, s) > inner_w) fail(s, multi(0));
}


// ─── Board v2 (480x480 only) ─────────────────────────────────────────────────

static Box vbox(LayoutRect r) { return { r.x, r.y, r.w, r.h }; }

// Widest "h:mm" the header clock can draw in either format (digits only).
static int v2_widest_hm(const lv_font_t* f) {
    char buf[8];
    int hw = 0, mw = 0;
    for (int h = 0; h < 24; h++) {
        snprintf(buf, sizeof(buf), "%d:", h);          // 12-hour: 1..12 unpadded
        if (h >= 1 && h <= 12) hw = text_w(f, buf) > hw ? text_w(f, buf) : hw;
        snprintf(buf, sizeof(buf), "%02d:", h);        // 24-hour
        hw = text_w(f, buf) > hw ? text_w(f, buf) : hw;
    }
    for (int m = 0; m < 60; m++) {
        snprintf(buf, sizeof(buf), "%02d", m);
        mw = text_w(f, buf) > mw ? text_w(f, buf) : mw;
    }
    return hw + mw;
}

// One v2 screen state: its rects, checked on the glass, apart, in 72..476.
static void check_state(const char* what, const Box* b, int n) {
    for (int i = 0; i < n; i++) {
        check_on_glass(what, b[i], 8);
        if (b[i].y < 72 || b[i].y + b[i].h > 476) fail(what, b[i]);
        if (b[i].x < 0 || b[i].x + b[i].w > P->w) fail(what, b[i]);
        for (int j = 0; j < i; j++) check_apart(what, b[j], b[i]);
    }
}

static void check_v2() {
    if (!L.v2) return;
    // Header: corner Clawd, clock, pill apart and inside 70 px.
    const Box clawd = vbox(L.v2_clawd), pill = vbox(L.v2_pill_box);
    check_on_glass("v2 corner Clawd", clawd);
    check_on_glass("v2 pill", pill, 8);
    if (clawd.y + 30 * 2 > 70) fail("v2 jump headroom", clawd);
    if (pill.y < 0 || pill.y + pill.h > 70) fail("v2 pill vs header", pill);
    const int clock_h = line_h(L.v2_clock_font);
    const int hm = v2_widest_hm(L.v2_clock_font);
    const int ampm = text_w(L.v2_ampm_font, "AM") > text_w(L.v2_ampm_font, "PM")
                   ? text_w(L.v2_ampm_font, "AM") : text_w(L.v2_ampm_font, "PM");
    const Box clock = { L.v2_clock_x, L.v2_clock_y, hm + 8 + ampm, clock_h };
    check_on_glass("v2 clock", clock);
    check_apart("v2 clock vs corner Clawd", clock, clawd);
    if (clock.y < 0 || clock.y + clock.h > 70) fail("v2 clock vs header", clock);
    if (clock.x < clawd.x + clawd.w) fail("v2 clock left of Clawd", clock);
    if (clock.x + clock.w > pill.x - 8) fail("v2 clock vs pill", clock);
    for (const char* s : { "DESK", "PHONE" })
        if (text_w(L.v2_pill_font, s) > pill.w) fail(s, pill);

    // Normal: four account rows.
    Box rows[4];
    for (int i = 0; i < 4; i++) rows[i] = vbox(L.v2_row[i]);
    check_state("v2 rows", rows, 4);
    for (int i = 0; i < 4; i++) {
        if (L.v2_row[i].h != 94) fail("v2 row height", rows[i]);
        if (line_h(L.v2_name_font) > L.v2_row[i].h || line_h(L.v2_pct_font) > L.v2_row[i].h) fail("v2 row text", rows[i]);
    }
    if (L.v2_row[0].y != 72) fail("v2 row start", rows[0]);
    if (L.v2_row[1].y - (L.v2_row[0].y + 94) != 8) fail("v2 row gap", rows[1]);
    if (text_w(L.v2_pct_font, "100%") + 200 > L.v2_row[0].w) fail("v2 row: no room for a name", rows[0]);

    // Chat cards: title + project line stacked, with the 36 px icon to the left.
    const int card_text = line_h(L.v2_title_font) + line_h(L.v2_sub_font);

    // 1 chat.
    Box s1[5];
    s1[0] = vbox(L.v2_chat1);
    for (int i = 0; i < 4; i++) s1[1 + i] = vbox(L.v2_compact1[i]);
    check_state("v2 1 chat", s1, 5);
    if (L.v2_chat1.h != 104 || L.v2_chat1.y != 72) fail("v2 chat1", s1[0]);
    if (card_text > L.v2_chat1.h) fail("v2 chat1 text", s1[0]);
    for (int i = 0; i < 4; i++) {
        if (L.v2_compact1[i].h != 64) fail("v2 compact1 h", s1[1 + i]);
        if (line_h(L.v2_cname1_font) > 64 || line_h(L.v2_cpct1_font) > 64) fail("v2 compact1 text", s1[1 + i]);
    }
    if (text_w(L.v2_cpct1_font, "100%") + 140 > L.v2_compact1[0].w) fail("v2 compact1 room", s1[1]);

    // 2 chats.
    Box s2[6];
    for (int i = 0; i < 2; i++) { s2[i] = vbox(L.v2_chat2[i]); if (L.v2_chat2[i].h != 92) fail("v2 chat2 h", s2[i]); }
    for (int i = 0; i < 4; i++) {
        s2[2 + i] = vbox(L.v2_compact2[i]);
        if (L.v2_compact2[i].h != 48) fail("v2 compact2 h", s2[2 + i]);
        if (line_h(L.v2_cname2_font) > 48 || line_h(L.v2_cpct2_font) > 48) fail("v2 compact2 text", s2[2 + i]);
    }
    check_state("v2 2 chats", s2, 6);
    if (card_text > 92) fail("v2 chat2 text", s2[0]);
    if (text_w(L.v2_cpct2_font, "100%") + 120 > L.v2_compact2[0].w) fail("v2 compact2 room", s2[2]);

    // 3 and 4 (5+ uses 4) chats: equal cards filling 72..476.
    for (int n : { 3, 4 }) {
        const int h = n == 3 ? L.v2_chat_h3 : L.v2_chat_h4;
        Box s[4];
        for (int i = 0; i < n; i++) s[i] = { L.v2_row[0].x, 72 + i * (h + L.v2_chat_gap), L.v2_row[0].w, h };
        check_state("v2 many chats", s, n);
        if (card_text > h) fail("v2 chat text", s[0]);
        if (476 - (s[n - 1].y + h) > n)  fail("v2 chats leave a gap at the bottom", s[n - 1]);
    }
    if (L.v2_chat_h3 <= L.v2_chat_h4) fail("v2 chat h3 vs h4", s2[0]);

    // Toast and night clock.
    const Box toast = vbox(L.v2_toast);
    check_on_glass("v2 toast", toast, 8);
    if (line_h(L.v2_title_font) + line_h(L.v2_sub_font) > toast.h) fail("v2 toast text", toast);
    if (toast.x + toast.w / 2 != P->w / 2 || toast.y + toast.h / 2 < P->h / 2 - 2 || toast.y + toast.h / 2 > P->h / 2 + 2)
        fail("v2 toast centred", toast);
    for (const char* s : { "Allow?", "Done", "Needs you" })
        if (text_w(L.v2_title_font, s) > toast.w - 32) fail(s, toast);
    const int night_w = v2_widest_hm(L.v2_night_font);
    const Box night = { (P->w - night_w) / 2, L.v2_night_y, night_w, line_h(L.v2_night_font) };
    check_on_glass("v2 night clock", night);
    const int pair_h = line_h(L.v2_night_font) + line_h(L.v2_ampm_font);
    const int top = L.v2_night_y, bottom = top + pair_h;
    if (abs(top - (P->h - bottom)) > 1) fail("v2 night pair centred", night);
    if (text_w(L.v2_ampm_font, "Wednesday, September 30") > P->w - 16) fail("v2 night date", night);
}

static void check_panel(const Panel& p) {
    P = &p;
    L = layout_compute({ p.w, p.h, p.round });

    // Header.
    check_on_glass("corner Clawd", logo_art());
    check_on_glass("battery", battery());
    check_apart("corner Clawd vs battery", logo_art(), battery());
    for (title_fmt = 0; title_fmt < 2; title_fmt++)
        if (L.title_font[title_fmt]) each_title(title_fmt == 1, check_title);
    if (p.w >= 200 && !L.title_font[0]) fail("no room for the title", { 0, 0, p.w, 0 });

    // Cards: on the glass, apart, below the header, above the status line.
    for (int i = 0; i < 2; i++) {
        check_on_glass("card", card(i), 8);
        check_apart("card vs corner Clawd", card(i), logo_art());
        check_apart("card vs battery", card(i), battery());
        for (title_fmt = 0; title_fmt < 2; title_fmt++) {
            const lv_font_t* f = L.title_font[title_fmt];
            if (!f) continue;
            check_apart("card vs title", card(i), { 0, L.title_y[title_fmt], p.w, ink_h(f) });
        }
    }
    check_apart("cards", card(0), card(1));

    // The first card alone (acct "week"), where ui.cpp draws it: centred on
    // the space both take, clear of the header.
    const Box lone = { layout_lone_card_x(L), layout_lone_card_y(L), L.card[0].w, L.card[0].h };
    check_on_glass("lone card", lone, 8);
    check_apart("lone card vs corner Clawd", lone, logo_art());
    check_apart("lone card vs battery", lone, battery());
    for (title_fmt = 0; title_fmt < 2; title_fmt++) {
        const lv_font_t* f = L.title_font[title_fmt];
        if (f) check_apart("lone card vs title", lone, { 0, L.title_y[title_fmt], p.w, ink_h(f) });
    }
    const int above = lone.y - L.card[0].y;
    const int below = L.card[1].y + L.card[1].h - (lone.y + lone.h);
    if (above < 0 || below < 0 || abs(above - below) > 1) fail("lone card not centred on the cards", lone);
    const int left = lone.x - L.card[0].x;
    const int right = L.card[1].x + L.card[1].w - (lone.x + lone.w);
    if (left < 0 || right < 0 || abs(left - right) > 1) fail("lone card not centred across the cards", lone);

    // Inside a card.
    const int inner_w = L.card[0].w - 2 * L.pad_x, inner_h = L.card[0].h - 2 * L.pad_y;
    const int pill_w = 2 * L.pill_pad_x + 4;   // padding + PILL_GAP
    for (int i : { 0, 1, 3, 4 })   // session, weekly, period, Codex: "100%" beside the pill
        if (text_w(L.pct_font, "100%") + pill_w + text_w(L.pill_font, L.pills[i]) > inner_w)
            fail("percentage vs pill", card(i == 0 ? 0 : 1));
    if (text_w(L.ent_pct_font, "100") + 4 + text_w(L.reset_font, "%") + pill_w
        + text_w(L.pill_font, L.pills[2]) > inner_w)
        fail("spending vs pill", card(0));
    for (const char* s : RESET_TEXT_WIDEST)
        if (text_w(L.reset_font, s) > inner_w) fail(s, card(0));
    check_resets_card();
    if (text_w(L.period_font, L.period_short ? PERIOD_TEXT_SHORT_WIDEST : PERIOD_TEXT_WIDEST) > inner_w)
        fail("period line", card(1));
    if (L.card[0].w >= 224 && L.period_short) fail("period line without its pace word", card(1));
    if (1 + 2 * L.pill_pad_y + ink_h(L.pill_font) > L.bar_y) fail("pill vs bar", card(0));
    if (ink_h(L.pct_font) > L.bar_y) fail("percentage vs bar", card(0));
    if (L.bar_y + L.bar_h > L.reset_y) fail("bar vs reset line", card(0));
    if (L.reset_y + ink_h(L.reset_font) > inner_h) fail("reset line vs card bottom", card(0));

    check_multi();
    check_v2();

    // Status line: every state word fits, under the cards, on the glass.
    if (L.status_w > p.w) fail("status line wider than the panel", { 0, 0, L.status_w, 0 });
    for (const char* s : STATUS_TEXT_REQUIRED) {
        if (text_w(L.status_font, s) > L.status_w) fail(s, status_box(s));
        check_on_glass("status line", status_box(s));
        check_apart("status line vs cards", status_box(s), card(1));
    }

    // Pairing hint: every variant's lines on the glass, apart, under the
    // header and over the status line.
    static const char* const* const SETS[] = { PAIR_TEXT_PWR, PAIR_TEXT_BOOT, PAIR_TEXT_TOUCH, PAIR_TEXT_CLEARED };
    const Box status = status_box(STATUS_TEXT_REQUIRED[0]);
    for (const char* const* set : SETS) {
        Box prev = { 0, 0, 0, 0 };
        for (int i = 0; i < 4; i++) {
            const char* s = i < 3 ? set[i] : PAIR_TEXT_HOLDING;
            const lv_font_t* f = L.pair_font[i];
            int w = text_w(f, s);
            int lines = 1;
            if (w > L.pair_w) {
                if (!L.pair_wrap) fail(s, { 0, L.pair_y + L.pair_line_y[i], w, 0 });
                lines = wrapped_lines(f, s, L.pair_w);
                w = L.pair_w;
            }
            const Box b = { (p.w - w) / 2, L.pair_y + L.pair_line_y[i], w, lines * line_h(f) };
            check_on_glass(s, b);
            check_apart("pairing line vs status line", b, status);
            check_apart("pairing line vs corner Clawd", b, logo_art());
            check_apart("pairing line vs battery", b, battery());
            if (i) check_apart("pairing lines", prev, b);
            prev = b;
        }
    }
}

static void test_every_panel_fits(void) {
    for (const Panel& p : PANELS) check_panel(p);
}

// The boards on main keep the layout they were tuned with.
static void test_multi_not_on_round(void) {
    TEST_ASSERT_FALSE(layout_compute({ 480, 480, true }).multi_ok);
    TEST_ASSERT_FALSE(layout_compute({ 320, 172, false }).multi_ok);   // side by side
}

static void test_large_480x480(void) {
    L = layout_compute({ 480, 480, false });
    TEST_ASSERT_EQUAL_INT16(20, L.card[0].x);   TEST_ASSERT_EQUAL_INT16(440, L.card[0].w);
    TEST_ASSERT_EQUAL_INT16(100, L.card[0].y);  TEST_ASSERT_EQUAL_INT16(150, L.card[0].h);
    TEST_ASSERT_EQUAL_INT16(266, L.card[1].y);
    TEST_ASSERT_EQUAL_INT16(183, layout_lone_card_y(L));   // (100 + 416 - 150) / 2
    TEST_ASSERT_EQUAL_INT16(20, layout_lone_card_x(L));
    TEST_ASSERT_EQUAL_INT16(56, L.bar_y);       TEST_ASSERT_EQUAL_INT16(24, L.bar_h);
    TEST_ASSERT_EQUAL_INT16(94, L.reset_y);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_48, L.pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_28, L.period_font);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_56, L.title_font[0]);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_56, L.title_font[1]);
    TEST_ASSERT_EQUAL_INT16(30, L.title_y[0]);  TEST_ASSERT_EQUAL_INT16(256, L.title_cx);
    TEST_ASSERT_EQUAL_INT16(20, L.logo_x);      TEST_ASSERT_EQUAL_INT16(20, L.logo_y);
    TEST_ASSERT_EQUAL_INT16(412, L.batt_x);     TEST_ASSERT_EQUAL_INT16(30, L.batt_y);
    TEST_ASSERT_EQUAL_PTR(&font_mono_32, L.status_font);
    TEST_ASSERT_EQUAL_INT16(-15, L.status_y);   TEST_ASSERT_EQUAL_INT16(440, L.status_w);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_48, L.pair_font[0]);
    TEST_ASSERT_EQUAL_INT16(100, L.pair_y);
    TEST_ASSERT_EQUAL_INT16(230, L.pair_line_y[3]);
    TEST_ASSERT_EQUAL_PTR(PILL_TEXT, L.pills);
    TEST_ASSERT_TRUE(L.multi_ok);
    TEST_ASSERT_EQUAL_INT16(20, L.multi[0].x);   TEST_ASSERT_EQUAL_INT16(440, L.multi[0].w);
    TEST_ASSERT_EQUAL_INT16(100, L.multi[0].y);  TEST_ASSERT_EQUAL_INT16(70, L.multi[0].h);
    TEST_ASSERT_EQUAL_INT16(182, L.multi[1].y);  // 12 px apart
    TEST_ASSERT_EQUAL_INT16(416, L.multi[3].y + L.multi[3].h);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_20, L.multi_label_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.multi_pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_14, L.multi_reset_font);
    TEST_ASSERT_EQUAL_INT16(12, L.multi_bar_h);
    // Both fits under a day out; a 12-hour weekday line keeps only its time.
    TEST_ASSERT_EQUAL(RESET_TIME_BOTH, reset_shown(RESET_TIME_BOTH, 12, false));
    TEST_ASSERT_EQUAL(RESET_TIME_TIME, reset_shown(RESET_TIME_BOTH, 12, true));
    TEST_ASSERT_EQUAL(RESET_TIME_BOTH, reset_shown(RESET_TIME_BOTH, 24, true));
}


static void test_v2_480x480(void) {
    L = layout_compute({ 480, 480, false });
    TEST_ASSERT_TRUE(L.v2);
    TEST_ASSERT_TRUE(L.multi_ok);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_48, L.v2_clock_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.v2_ampm_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_36, L.v2_name_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_44, L.v2_pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_44, L.v2_title_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_20, L.v2_sub_font);
    TEST_ASSERT_EQUAL_PTR(&font_mono_24, L.v2_pill_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_132, L.v2_night_font);
    TEST_ASSERT_EQUAL_INT16(72, L.v2_row[0].y);
    TEST_ASSERT_EQUAL_INT16(94, L.v2_row[3].h);
    TEST_ASSERT_LESS_OR_EQUAL_INT(476, L.v2_row[3].y + L.v2_row[3].h);
    TEST_ASSERT_LESS_OR_EQUAL_INT(70, L.v2_clawd.y + 30 * 2);
    TEST_ASSERT_LESS_OR_EQUAL_INT(70, L.v2_pill_box.y + L.v2_pill_box.h);
    // The widest clock, a gap and the wider of AM/PM end left of the pill.
    const int am = layout_text_width(L.v2_ampm_font, "AM"), pm = layout_text_width(L.v2_ampm_font, "PM");
    const int end = L.v2_clock_x + v2_widest_hm(L.v2_clock_font) + 8 + (am > pm ? am : pm);
    TEST_ASSERT_LESS_OR_EQUAL_INT(L.v2_pill_box.x - 8, end);
    TEST_ASSERT_GREATER_OR_EQUAL_INT(layout_text_width(L.v2_pill_font, "PHONE") + 28, L.v2_pill_box.w);
    // The mockup's 14 px sides and the pill 16 px from the right edge.
    TEST_ASSERT_EQUAL_INT16(14, L.v2_row[0].x);
    TEST_ASSERT_EQUAL_INT16(452, L.v2_row[0].w);
    TEST_ASSERT_EQUAL_INT16(480 - 16, L.v2_pill_box.x + L.v2_pill_box.w);
}

static void test_v2_not_on_round_or_row(void) {
    for (const Panel& p : PANELS) {
        const Layout l = layout_compute({ p.w, p.h, p.round });
        const bool want = p.w == 480 && p.h == 480 && !p.round;
        if (l.v2 != want) { snprintf(where, sizeof(where), "%s v2=%d", p.name, l.v2); TEST_FAIL_MESSAGE(where); }
    }
    TEST_ASSERT_FALSE(layout_compute({ 320, 172, false }).v2);   // side by side
    TEST_ASSERT_FALSE(layout_compute({ 466, 466, true }).v2);
}

// v2 only adds fields: the v1 cards and account rows are as they were.
static void test_v1_multi_unchanged(void) {
    L = layout_compute({ 480, 480, false });
    P = &PANELS[0];
    check_multi();
    TEST_ASSERT_EQUAL_INT16(100, L.multi[0].y);  TEST_ASSERT_EQUAL_INT16(70, L.multi[0].h);
    TEST_ASSERT_EQUAL_INT16(416, L.multi[3].y + L.multi[3].h);
    TEST_ASSERT_EQUAL_INT16(100, L.card[0].y);   TEST_ASSERT_EQUAL_INT16(150, L.card[0].h);
}

static void test_compact_368x448(void) {
    L = layout_compute({ 368, 448, false });
    TEST_ASSERT_EQUAL_INT16(96, L.card[0].y);   TEST_ASSERT_EQUAL_INT16(130, L.card[0].h);
    TEST_ASSERT_EQUAL_INT16(238, L.card[1].y);  TEST_ASSERT_EQUAL_INT16(328, L.card[0].w);
    TEST_ASSERT_EQUAL_INT16(48, L.bar_y);       TEST_ASSERT_EQUAL_INT16(78, L.reset_y);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_48, L.pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_56, L.title_font[0]);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.title_font[1]);   // 12-hour clock: one size down
    TEST_ASSERT_EQUAL_PTR(&font_styrene_20, L.period_font);     // period line: one size down
    TEST_ASSERT_EQUAL_PTR(&font_styrene_28, L.pair_font[0]);
    TEST_ASSERT_EQUAL_INT16(-15, L.status_y);
}

// 320 wide is too narrow for the large rows: Styrene 32 numbers and
// Styrene 18 pills and reset lines, not the 240x240 design's type.
static void test_medium_320x480(void) {
    L = layout_compute({ 320, 480, false });
    TEST_ASSERT_EQUAL_INT16(8, L.card[0].x);    TEST_ASSERT_EQUAL_INT16(304, L.card[0].w);
    TEST_ASSERT_EQUAL_INT16(107, L.card[0].y);  TEST_ASSERT_EQUAL_INT16(133, L.card[0].h);
    TEST_ASSERT_EQUAL_INT16(263, L.card[1].y);
    TEST_ASSERT_EQUAL_INT16(49, L.bar_y);       TEST_ASSERT_EQUAL_INT16(79, L.reset_y);
    TEST_ASSERT_FALSE(L.small_icons);
    TEST_ASSERT_EQUAL_INT16(LAYOUT_BATT_W_MID, L.batt_w);
    TEST_ASSERT_EQUAL_INT16(276, L.batt_x);     TEST_ASSERT_EQUAL_INT16(7, L.batt_y);
    TEST_ASSERT_EQUAL_INT16(4, L.title_y[0]);   TEST_ASSERT_EQUAL_INT16(161, L.title_cx);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_44, L.title_font[0]);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.title_font[1]);   // 12-hour clock: one size down
    TEST_ASSERT_EQUAL_PTR(&font_styrene_32, L.pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.ent_pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_18, L.pill_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_18, L.reset_font);
    TEST_ASSERT_EQUAL_PTR(PILL_TEXT, L.pills);
    TEST_ASSERT_EQUAL_PTR(&font_mono_24, L.status_font);
    TEST_ASSERT_EQUAL_INT16(-15, L.status_y);
    // Room for every reset line: "Resets 4d 20h (Wed 10:00pm)" is the widest.
    for (int fmt : { 12, 24 })
        for (bool day : { false, true }) {
            TEST_ASSERT_EQUAL(RESET_TIME_TIME, reset_shown(RESET_TIME_TIME, fmt, day));
            TEST_ASSERT_EQUAL(RESET_TIME_BOTH, reset_shown(RESET_TIME_BOTH, fmt, day));
        }
}

static void test_large_410x502(void) {
    L = layout_compute({ 410, 502, false });
    TEST_ASSERT_EQUAL_INT16(100, L.card[0].y);  TEST_ASSERT_EQUAL_INT16(150, L.card[0].h);
    TEST_ASSERT_EQUAL_INT16(370, L.card[0].w);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_48, L.pair_font[0]);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.title_font[1]);
    TEST_ASSERT_EQUAL_INT16(-15, L.status_y);
}

static void test_small_240x240(void) {
    L = layout_compute({ 240, 240, false });
    TEST_ASSERT_EQUAL_INT16(8, L.card[0].x);    TEST_ASSERT_EQUAL_INT16(224, L.card[0].w);
    TEST_ASSERT_EQUAL_INT16(44, L.card[0].y);   TEST_ASSERT_EQUAL_INT16(74, L.card[0].h);
    TEST_ASSERT_EQUAL_INT16(124, L.card[1].y);
    TEST_ASSERT_EQUAL_INT16(30, L.bar_y);       TEST_ASSERT_EQUAL_INT16(12, L.bar_h);
    TEST_ASSERT_EQUAL_INT16(46, L.reset_y);
    TEST_ASSERT_TRUE(L.small_icons);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.title_font[0]);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.title_font[1]);
    TEST_ASSERT_EQUAL_INT16(4, L.title_y[0]);   TEST_ASSERT_EQUAL_INT16(128, L.title_cx);
    TEST_ASSERT_EQUAL_INT16(208, L.batt_x);     TEST_ASSERT_EQUAL_INT16(10, L.batt_y);
    TEST_ASSERT_EQUAL_PTR(&font_mono_18, L.status_font);
    TEST_ASSERT_EQUAL_INT16(-10, L.status_y);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_20, L.pair_font[0]);
    TEST_ASSERT_EQUAL_INT16(112, L.pair_line_y[3]);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_14, L.period_font);
}

// Too short to stack: the cards sit side by side, and a lone card centres
// on the space both take.
static void test_row_320x172(void) {
    L = layout_compute({ 320, 172, false });
    TEST_ASSERT_EQUAL_INT16(L.card[0].y, L.card[1].y);
    TEST_ASSERT_EQUAL_INT16(L.card[0].w, L.card[1].w);
    TEST_ASSERT_GREATER_THAN_INT16(L.card[0].x + L.card[0].w, L.card[1].x);
    TEST_ASSERT_EQUAL_INT16((320 - L.card[0].w) / 2, layout_lone_card_x(L));
    TEST_ASSERT_EQUAL_INT16(L.card[0].y, layout_lone_card_y(L));
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_tiempos_34, L.ent_pct_font);   // the serif, as on SMALL
    TEST_ASSERT_EQUAL_PTR(PILL_TEXT, L.pills);
    // A half-width card has no room for the pace word, even in the smallest
    // type: the period line is "Resets May 30" and the bar's colour shows
    // the pace.
    TEST_ASSERT_TRUE(L.period_short);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_12, L.period_font);
}

// Kerned, per-glyph-rounded widths, as lv_font_get_glyph_width sums them.
// The Codex Resets card in card[1]: the header row (title, count pill with
// its ticket), then the chip grid, all inside the card's padding; each chip
// holds its widest text; the empty and undated lines fit the first row.
static void check_resets_card(void) {
    static const int ticket_w[] = { 28, 14, 11 }, ticket_h[] = { 20, 10, 8 };
    const int inner_w = L.card[1].w - 2 * L.pad_x, inner_h = L.card[1].h - 2 * L.pad_y;
    const Box c = card(1);
    if (!L.resets_title || !L.resets_font || L.resets_cols < 1 || L.resets_rows < 1) fail("resets card unset", c);
    const int t = L.resets_ticket;
    if (ticket_h[t] > ink_h(L.pill_font)) fail("ticket taller than the pill text", c);
    const int pill_w = 2 * L.pill_pad_x + ticket_w[t] + L.resets_icon_gap + text_w(L.pill_font, RESETS_COUNT_WIDEST);
    if (text_w(L.pill_font, L.resets_title) + L.resets_gap + pill_w > inner_w) fail("resets title vs pill", c);
    const int pill_h = line_h(L.pill_font) + 2 * L.pill_pad_y;
    if (L.resets_chips_y < 1 + pill_h) fail("chips vs header", c);
    const int grid_h = L.resets_rows * L.resets_chip_h + (L.resets_rows - 1) * L.resets_gap;
    if (L.resets_chips_y + grid_h > inner_h) fail("chips vs card bottom", c);
    const int cell_w = (inner_w - (L.resets_cols - 1) * L.resets_gap) / L.resets_cols;
    for (const char* s : RESETS_CHIP_WIDEST)
        if (text_w(L.resets_font, s) > cell_w) fail(s, c);
    if (ink_h(L.resets_font) > L.resets_chip_h) fail("chip text vs chip", c);
    const int last = sizeof(RESETS_EMPTY) / sizeof(RESETS_EMPTY[0]) - 1;
    if (text_w(L.resets_font, RESETS_EMPTY[last]) > inner_w) fail("no resets line", c);
    if (text_w(L.resets_font, RESETS_UNDATED[last]) > inner_w) fail("undated line", c);
}

static void test_text_width(void) {
    TEST_ASSERT_EQUAL_INT32(371, layout_text_width(&font_styrene_28, "for 3 seconds, then release"));
    TEST_ASSERT_EQUAL_INT32(0, layout_text_width(&font_styrene_28, ""));
}

static void print_layouts(void) {
    for (const Panel& p : PANELS) {
        L = layout_compute({ p.w, p.h, p.round });
        char msg[200];
        snprintf(msg, sizeof(msg), "%-22s %3dx%-3d cards x%d y%d/%d %dx%d  status y%d w%d  title %s  pills %s",
                 p.name, p.w, p.h, L.card[0].x, L.card[0].y, L.card[1].y, L.card[0].w, L.card[0].h,
                 L.status_y, L.status_w, L.title_font[0] ? "yes" : "hidden", L.pills[0]);
        TEST_MESSAGE(msg);
        snprintf(msg, sizeof(msg), "%-22s resets: title \"%s\" ticket %d, chips %dx%d in a %dpx-line font, %d tall, gap %d, y %d",
                 p.name, L.resets_title, L.resets_ticket, L.resets_cols, L.resets_rows,
                 L.resets_font->line_height, L.resets_chip_h, L.resets_gap, L.resets_chips_y);
        TEST_MESSAGE(msg);
        for (int fmt : { 12, 24 }) {
            snprintf(msg, sizeof(msg), "%-22s reset time %d h (under a day / days): clock %s/%s, both %s/%s",
                     p.name, fmt, mode_name(reset_shown(RESET_TIME_TIME, fmt, false)),
                     mode_name(reset_shown(RESET_TIME_TIME, fmt, true)),
                     mode_name(reset_shown(RESET_TIME_BOTH, fmt, false)),
                     mode_name(reset_shown(RESET_TIME_BOTH, fmt, true)));
            TEST_MESSAGE(msg);
        }
    }
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_every_panel_fits);
    RUN_TEST(test_large_480x480);
    RUN_TEST(test_multi_not_on_round);
    RUN_TEST(test_v2_480x480);
    RUN_TEST(test_v2_not_on_round_or_row);
    RUN_TEST(test_v1_multi_unchanged);
    RUN_TEST(test_compact_368x448);
    RUN_TEST(test_medium_320x480);
    RUN_TEST(test_large_410x502);
    RUN_TEST(test_small_240x240);
    RUN_TEST(test_row_320x172);
    RUN_TEST(test_text_width);
    RUN_TEST(print_layouts);
    return UNITY_END();
}
