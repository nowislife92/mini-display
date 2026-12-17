#pragma once
#include "theme.h"
#include <lvgl.h>
LV_FONT_DECLARE(font_styrene_16);
LV_FONT_DECLARE(font_styrene_18);
LV_FONT_DECLARE(font_styrene_20);
LV_FONT_DECLARE(font_styrene_24);
LV_FONT_DECLARE(font_styrene_17);
LV_FONT_DECLARE(font_styrene_30);
LV_FONT_DECLARE(font_styrene_28);
LV_FONT_DECLARE(font_styrene_36);
LV_FONT_DECLARE(font_styrene_44);
LV_FONT_DECLARE(font_styrene_48);
LV_FONT_DECLARE(font_styrene_22);
LV_FONT_DECLARE(font_styrene_26);
LV_FONT_DECLARE(font_styrene_52);
LV_FONT_DECLARE(font_styrene_96);
LV_FONT_DECLARE(font_styrene_132);
#define FONT(size) (&font_styrene_##size)
static inline bool light() { return theme_hex(TH_BG) > 0x808080; }
// Decorative marks only. Small text and secondary labels use THEME_DIM.
static inline lv_color_t faint() { return lv_color_hex(light() ? 0x85837D : 0x66655F); }
static inline lv_color_t hair() { return lv_color_hex(light() ? 0xE2E0DB : 0x1E1E1E); }
static inline void box(lv_layer_t* g, int x, int y, int w, int h, lv_color_t color, int radius = 0,
                       int opacity = 255) {
    if (w <= 0 || h <= 0)
        return;
    lv_area_t a = {x, y, x + w - 1, y + h - 1};
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = radius;
    d.bg_color = color;
    d.bg_opa = opacity;
    lv_draw_rect(g, &d, &a);
}
static inline void stroke(lv_layer_t* g, int x, int y, int x2, int y2, lv_color_t ink, int width = 2) {
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.p1.x = x;
    d.p1.y = y;
    d.p2.x = x2;
    d.p2.y = y2;
    d.color = ink;
    d.width = width;
    d.round_start = d.round_end = 1;
    lv_draw_line(g, &d);
}
static inline void word(lv_layer_t* g, int x, int y, const lv_font_t* font, lv_color_t ink, const char* s,
                        int width = 0) {
    if (!s || !*s)
        return;
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.color = ink;
    d.font = font;
    d.text = s;
    d.text_local = 1;
    if (width)
        d.align = LV_TEXT_ALIGN_CENTER;
    lv_area_t a = {x, y, width ? x + width - 1 : 479, y + lv_font_get_line_height(font) - 1};
    lv_draw_label(g, &d, &a);
}
