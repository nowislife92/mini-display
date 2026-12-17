#include "layout.h"
#include <math.h>
#include <algorithm>
#include <stdio.h>

LV_FONT_DECLARE(font_styrene_22);
LV_FONT_DECLARE(font_styrene_26);
LV_FONT_DECLARE(font_styrene_52);   // tile percentages
LV_FONT_DECLARE(font_styrene_96);   // detail percentages and temperature
LV_FONT_DECLARE(font_styrene_132);  // clock digits only: digits, ':', space, "A", "M", "P"
LV_FONT_DECLARE(font_styrene_48);
LV_FONT_DECLARE(font_styrene_44);
LV_FONT_DECLARE(font_styrene_36);
LV_FONT_DECLARE(font_styrene_17);
LV_FONT_DECLARE(font_styrene_30);
LV_FONT_DECLARE(font_styrene_28);
LV_FONT_DECLARE(font_styrene_24);
LV_FONT_DECLARE(font_styrene_20);
LV_FONT_DECLARE(font_styrene_18);
LV_FONT_DECLARE(font_styrene_16);

// ─── Text metrics ────────────────────────────────────────────────────────────

static uint32_t next_codepoint(const char** p) {
    const uint8_t* s = (const uint8_t*)*p;
    uint32_t cp;
    int n;
    if (s[0] == 0)               return 0;
    if (s[0] < 0x80)             { cp = s[0];        n = 1; }
    else if ((s[0] >> 5) == 0x6) { cp = s[0] & 0x1F; n = 2; }
    else if ((s[0] >> 4) == 0xE) { cp = s[0] & 0x0F; n = 3; }
    else                         { cp = s[0] & 0x07; n = 4; }
    for (int i = 1; i < n; i++) {
        if ((s[i] & 0xC0) != 0x80) { *p += i; return 0xFFFD; }
        cp = (cp << 6) | (s[i] & 0x3F);
    }
    *p += n;
    return cp;
}

int32_t layout_text_width(const lv_font_t* font, const char* text) {
    int32_t w = 0;
    uint32_t cp = next_codepoint(&text);
    while (cp) {
        const uint32_t next = next_codepoint(&text);
        w += lv_font_get_glyph_width(font, cp, next);
        cp = next;
    }
    return w;
}

static int16_t line_h(const lv_font_t* f) { return (int16_t)lv_font_get_line_height(f); }

// All rows share the same drift. A hidden row has zero height and takes
// neither its line box nor its gap. Reserve the actual T1/T2 bounds.
NightStack layout_night(NightSize time, NightSize date, NightSize weather, NightSize signals,
                        int dx, int dy, bool pill, bool brightness) {
    const int width = std::max({time.w, date.w, weather.w, signals.w});
    const int slack = std::max(0, (NIGHT_WIDTH - width) / 2);
    const int center = 240 + std::clamp(dx, -slack, slack);
    const int date_y = time.h + 12;
    const int weather_y = date_y + date.h + (weather.h ? 28 : 0);
    const int signals_y = weather_y + weather.h + (signals.h ? 16 : 0);
    const int h = signals_y + signals.h;
    const int top = pill ? 72 : 0;
    const int bottom = brightness ? 306 : 480;
    const int min_y = std::max(NIGHT_MARGIN, top);
    const int max_y = std::min(480 - NIGHT_MARGIN, bottom) - h;
    const int y = std::clamp((top + bottom - h) / 2 + dy, min_y, std::max(min_y, max_y));
    return {center, y, y + date_y, y + weather_y, y + signals_y};
}

static int16_t widest_hm(const lv_font_t* f) {
    char buf[8];
    int32_t hw = 0, mw = 0;
    for (int h = 0; h < 24; h++) {
        snprintf(buf, sizeof(buf), "%d:", h ? (h > 12 ? h - 12 : h) : 12);
        if (layout_text_width(f, buf) > hw) hw = layout_text_width(f, buf);
        snprintf(buf, sizeof(buf), "%02d:", h);
        if (layout_text_width(f, buf) > hw) hw = layout_text_width(f, buf);
    }
    for (int m = 0; m < 60; m++) {
        snprintf(buf, sizeof(buf), "%02d", m);
        if (layout_text_width(f, buf) > mw) mw = layout_text_width(f, buf);
    }
    return (int16_t)(hw + mw);
}

// Board v2: fixed 480x480 geometry (the owner's sizes), accepted only when
// every rect and string measures out on the glass; else v2 stays false.
LayoutRect layout_tile(int index, int count) {
    const int cols = count == 4 ? 2 : 1;
    const int height = 388 / (count == 3 ? 3 : 2);
    return {(int16_t)(20 + index % cols * 220), (int16_t)(76 + index / cols * height), (int16_t)(440 / cols),
            (int16_t)height};
}

int layout_tile_hit(int x,int y,int count){
    if (count<2 || count>4) return -1;
    for(int i=0;i<count;++i){
        const auto t=layout_tile(i,count);
        // Do not promote a press on the hairline or gutter to its neighbour.
        if (x>=t.x+5 && x<t.x+t.w-5 && y>=t.y+5 && y<t.y+t.h-5) return i;
    }
    return -1;
}

// Reserve the actual status at the right edge. Keep a 16 px quiet zone
// either side of the mascot, including his widest pointing frame.
HeaderFit layout_header(const char* hour, const char* meridiem, const char* temperature, const char* title) {
    const int clock_end = 26 + layout_text_width(&font_styrene_30, hour) +
                          (*meridiem ? 5 + layout_text_width(&font_styrene_17, meridiem) : 0);
    const int status = 454 - (*title ? 22 + layout_text_width(&font_styrene_30, title) : 0);
    const int number = *temperature ? layout_text_width(&font_styrene_30, temperature) + 10 : 0;
    int icon = number ? 26 : 0, inner = number ? 7 : 0;
    int gap = number ? 26 : 0, link = clock_end + 17;
    auto spare = [&] { return status - gap - number - inner - icon - (link + 10) - 32; };
    if (number && spare() < 48) {
        gap = std::max(18, gap + spare() - 48);
        if (spare() < 48) { icon = 24; inner = 4; }
        if (spare() < 48) link -= std::min(4, 48 - spare());
    }
    const int start = status - gap - number - inner - icon;
    // Seat is the origin of the default 48 px sprite. Wide or compact
    // frames share the same centre and scale uniformly only if necessary.
    const int seat = (link + 10 + start - 48) / 2;
    const int width = 2 * std::max(0, std::min(seat + 24 - (link + 10), start - (seat + 24)) - 16);
    return {link, seat, start, status - gap, status, icon, start + icon + inner, width};
}
static void fit_v2(Layout& L, bool round) {
    L.v2 = false;
    if (round || L.w != 480 || L.h != 480) return;
    const int16_t HEADER = 72, clock_x = 26;
    const lv_font_t *clock = &font_styrene_30, *ampm = &font_styrene_17, *pillf = &font_styrene_30;
    const lv_font_t *title = &font_styrene_44, *sub = &font_styrene_24, *night = &font_styrene_132;
    const lv_font_t *name = &font_styrene_24, *pct = &font_styrene_52;
    const auto header=layout_header("1:48","PM","");
    const LayoutRect clawd = {int16_t(header.seat), 6, 48, 60},
           pill = {int16_t(header.status_x), 16, int16_t(454-header.status_x), 40}, chats = {14, 72, 452, 404};
    if (layout_text_width(pillf, "Phone") + 22 > pill.w || line_h(pillf) > pill.h) return;
    const int16_t list_h = 112;
    const lv_font_t* fit[V2_FIT_FONTS] = {&font_styrene_48, &font_styrene_44, &font_styrene_36,
                                          &font_styrene_28, &font_styrene_24};
    const int16_t card_text = (int16_t)(line_h(title) + line_h(sub));
    LayoutRect rows[4];
    for (int i = 0; i < 4; i++)
        rows[i] = layout_tile(i, 4);
    // Toast: a centred box for a big word over a line.
    const int16_t toast_w = 360, toast_h = (int16_t)(card_text + 40);
    if (layout_text_width(title, "Needs you") > toast_w - 32) return;
    const LayoutRect toast = { (int16_t)((L.w - toast_w) / 2), (int16_t)((L.h - toast_h) / 2), toast_w, toast_h };

    if (widest_hm(night) > NIGHT_WIDTH ||
        layout_text_width(&font_styrene_24, "Wednesday, September 30") > NIGHT_WIDTH) return;

    L.v2_clawd = clawd;
    L.v2_clock_x = clock_x;
    L.v2_clock_y = (int16_t)((HEADER - line_h(clock)) / 2);
    L.v2_pill_box = pill;
    for (int i = 0; i < 4; i++) L.v2_row[i] = rows[i];
    L.v2_chats = chats;
    L.v2_list_h = list_h;
    L.v2_toast = toast;
    L.v2_clock_font = clock; L.v2_ampm_font = ampm; L.v2_name_font = name; L.v2_pct_font = pct;
    L.v2_title_font = title; L.v2_sub_font = sub; L.v2_pill_font = pillf; L.v2_night_font = night;
    L.v2_picker_font = &font_styrene_44;
    for (int i = 0; i < V2_FIT_FONTS; i++) L.v2_fit[i] = fit[i];
    L.v2 = true;
}

Layout layout_compute(const LayoutShape& shape) {
    Layout L = {};
    L.w = shape.w;
    L.h = shape.h;

    fit_v2(L,shape.round);
    return L;
}
