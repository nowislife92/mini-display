#pragma once
#include <stdint.h>
#include <lvgl.h>
struct LayoutShape {
    int16_t w, h;
    bool    round;
};

struct LayoutRect { int16_t x, y, w, h; };

constexpr int NIGHT_MARGIN = 24;
constexpr int NIGHT_WIDTH = 480 - 2 * NIGHT_MARGIN;
struct NightSize { int w, h; };
struct NightStack { int center, time, date, weather, signals; };
NightStack layout_night(NightSize time, NightSize date, NightSize weather, NightSize signals,
                        int dx, int dy, bool pill, bool brightness);

struct HeaderFit {
    int link_center, seat, weather_x, weather_end, status_x;
    int weather_diameter, temperature_x, seat_width;
};
HeaderFit layout_header(const char* hour, const char* meridiem, const char* temperature, const char* status = "8 chats");
struct Layout {
    int16_t w, h;

    bool    v2;
    LayoutRect v2_clawd;
    int16_t v2_clock_x, v2_clock_y;
    LayoutRect v2_pill_box;
    LayoutRect v2_row[4];
    LayoutRect v2_chats;
    int16_t v2_list_h;
    LayoutRect v2_toast;
    const lv_font_t* v2_clock_font;
    const lv_font_t* v2_ampm_font;
    const lv_font_t* v2_name_font;
    const lv_font_t* v2_pct_font;
    const lv_font_t* v2_title_font;
    const lv_font_t* v2_sub_font;
    const lv_font_t* v2_pill_font;
    const lv_font_t* v2_night_font;
    const lv_font_t* v2_picker_font;   // the Desk Status picker's word
    // Full-ASCII Styrene, largest first (48 44 36 28 24): the chats' names
    // and who's asking shrink through these to fit instead of being cut.
#define V2_FIT_FONTS 5
    const lv_font_t* v2_fit[V2_FIT_FONTS];
};
Layout layout_compute(const LayoutShape& shape);
int32_t layout_text_width(const lv_font_t* font, const char* text);

// H3 tile area. Two or three accounts each take the full width.
// The touch controller reports unrotated glass coordinates. Invert the same
// square-panel rotation the flush routine applies to each pixel.
inline void glass_to_screen(uint16_t* x,uint16_t* y,int q) {
    const int tx=*x, ty=*y;
    if(tx>479 || ty>479){*x=*y=65535;return;}
    switch(q&3){
    case 1:*x=ty;*y=479-tx;break;
    case 2:*x=479-tx;*y=479-ty;break;
    case 3:*x=479-ty;*y=tx;break;
    }
}
int layout_tile_hit(int x,int y,int count);
LayoutRect layout_tile(int index, int count);
