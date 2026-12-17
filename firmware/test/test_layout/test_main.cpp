// Measure the shipped Mini Display scene with its real fonts.
#include <unity.h>
#include <stdio.h>
#include <initializer_list>
#include <math.h>
#include "../../src/layout.cpp"
#include "../../src/boards/waveshare_amoled_216/touch_frame.h"
static Layout L;
static void test_mini_tile_bounds() {
    L = layout_compute({480,480,false});
    TEST_ASSERT_LESS_OR_EQUAL_INT(L.v2_pill_box.x - 16, L.v2_clawd.x + L.v2_clawd.w);
    const int label = layout_text_width(L.v2_pct_font, "100%");
    TEST_ASSERT_LESS_OR_EQUAL_INT(196, layout_text_width(&font_styrene_20, "Resets 23h 59m"));
    TEST_ASSERT_LESS_OR_EQUAL_INT(196, layout_text_width(&font_styrene_20, "Out in 23h 59m"));
    TEST_ASSERT_LESS_OR_EQUAL_INT(416, layout_text_width(&font_styrene_96, "100%") + 8 +
                                        layout_text_width(&font_styrene_26, "left"));
    TEST_ASSERT_LESS_OR_EQUAL_INT(416, layout_text_width(&font_styrene_26, "Resets Wed 12:59 PM"));
    TEST_ASSERT_LESS_OR_EQUAL_INT(416, layout_text_width(&font_styrene_22, "Weekly  100% used"));
    for (int n=2; n<=4; ++n) {
        for (int i=0; i<n; ++i) {
            const auto t = layout_tile(i,n);
            TEST_ASSERT_GREATER_OR_EQUAL_INT(20,t.x);
            TEST_ASSERT_GREATER_OR_EQUAL_INT(76,t.y);
            TEST_ASSERT_LESS_OR_EQUAL_INT(460,t.x+t.w);
            TEST_ASSERT_LESS_OR_EQUAL_INT(464,t.y+t.h);
            TEST_ASSERT_LESS_OR_EQUAL_INT(t.w-24,label);
            TEST_ASSERT_LESS_OR_EQUAL_INT(t.w-24,layout_text_width(&font_styrene_20,"Back in 6d 23h"));
            TEST_ASSERT_LESS_OR_EQUAL_INT(t.w-24,layout_text_width(&font_styrene_20,"Won't run out"));
            for(int j=0;j<i;++j) {
                const auto prev=layout_tile(j,n);
                TEST_ASSERT_TRUE(prev.x+prev.w<=t.x || prev.y+prev.h<=t.y);
            }
        }
    }
}

static void test_v2_480x480(void) {
    L = layout_compute({ 480, 480, false });
    TEST_ASSERT_TRUE(L.v2);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_30, L.v2_clock_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_17, L.v2_ampm_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.v2_name_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_52, L.v2_pct_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_44, L.v2_title_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_24, L.v2_sub_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_30, L.v2_pill_font);
    TEST_ASSERT_EQUAL_PTR(&font_styrene_132, L.v2_night_font);
    TEST_ASSERT_EQUAL_INT16(76, L.v2_row[0].y);
    TEST_ASSERT_EQUAL_INT16(194, L.v2_row[3].h);
    TEST_ASSERT_LESS_OR_EQUAL_INT(476, L.v2_row[3].y + L.v2_row[3].h);
    TEST_ASSERT_LESS_OR_EQUAL_INT(70, L.v2_clawd.y + 30 * 2);
    TEST_ASSERT_LESS_OR_EQUAL_INT(70, L.v2_pill_box.y + L.v2_pill_box.h);
    // The widest clock, a gap and the wider of AM/PM end left of the pill.
    const int am = layout_text_width(L.v2_ampm_font, "AM"), pm = layout_text_width(L.v2_ampm_font, "PM");
    const int end = L.v2_clock_x + widest_hm(L.v2_clock_font) + 8 + (am > pm ? am : pm);
    TEST_ASSERT_LESS_OR_EQUAL_INT(L.v2_pill_box.x - 8, end);
    for (const char* name : {"Here", "Phone", "Away"})
        TEST_ASSERT_GREATER_OR_EQUAL_INT(layout_text_width(L.v2_pill_font, name) + 13 + 9, L.v2_pill_box.w);
    TEST_ASSERT_EQUAL_INT16(16, L.v2_pill_box.y);
    TEST_ASSERT_EQUAL_INT16(40, L.v2_pill_box.h);
    // The final word ends 26 pixels from the right edge.
    TEST_ASSERT_EQUAL_INT16(20, L.v2_row[0].x);
    TEST_ASSERT_EQUAL_INT16(220, L.v2_row[0].w);
    TEST_ASSERT_EQUAL_INT16(480 - 26, L.v2_pill_box.x + L.v2_pill_box.w);
}

static void test_header_slots() {
    for (auto title : {"Here", "Phone", "Away", "1 chat", "3 chats"}) {
        const auto fit = layout_header("1:48", "PM", "41", title);
        TEST_ASSERT_EQUAL_INT(454, fit.status_x + 22 + layout_text_width(&font_styrene_30, title));
        TEST_ASSERT_GREATER_OR_EQUAL_INT(18, fit.status_x - fit.weather_end);
        TEST_ASSERT_INT_WITHIN(1, fit.seat - fit.link_center - 10, fit.weather_x - fit.seat - 48);
    }
    const auto h = layout_header("1:48", "PM", "41");
    TEST_ASSERT_GREATER_OR_EQUAL_INT(18, h.status_x - h.weather_end);
    TEST_ASSERT_GREATER_THAN(h.seat, layout_header("1:48", "PM", "").seat);
    for (auto title : {"1 chat", "Phone", "Away"}) {
        for (auto temp : {"-12", "104", "56", ""}) {
            const auto fit = layout_header("12:58", "PM", temp, title);
            const int centre = fit.seat + 24;
            const int link_end = fit.link_center + 10; // widest USB mark
            TEST_ASSERT_INT_WITHIN(1, centre - link_end, fit.weather_x - centre);
            TEST_ASSERT_GREATER_OR_EQUAL_INT(16, centre - fit.seat_width / 2 - link_end);
            TEST_ASSERT_GREATER_OR_EQUAL_INT(16, fit.weather_x - centre - fit.seat_width / 2);
            TEST_ASSERT_GREATER_OR_EQUAL_INT(32, fit.seat_width);
            TEST_ASSERT_EQUAL_INT(454, fit.status_x + 22 + layout_text_width(&font_styrene_30, title));
            if (*temp) {
                TEST_ASSERT_GREATER_OR_EQUAL_INT(18, fit.status_x - fit.weather_end);
                TEST_ASSERT_GREATER_OR_EQUAL_INT(24, fit.weather_diameter);
            }
        }
    }
    for (const char* clock : {"12:58", "11:11", "23:58", "9:48"})
        for (const char* t : {"-17", "104", "41", ""}) {
            auto fit = layout_header(clock, "PM", t);
            TEST_ASSERT_EQUAL_INT(h.status_x, fit.status_x);
            TEST_ASSERT_LESS_OR_EQUAL_INT(fit.seat + 24 - fit.seat_width / 2, fit.link_center + 26);
            TEST_ASSERT_LESS_OR_EQUAL_INT(fit.weather_x - 16, fit.seat + 24 + fit.seat_width / 2);
        }
}
static void test_text_width(void) {
    TEST_ASSERT_EQUAL_INT32(371, layout_text_width(&font_styrene_28, "for 3 seconds, then release"));
    TEST_ASSERT_EQUAL_INT32(0, layout_text_width(&font_styrene_28, ""));
}

#include "startup_state.h"

static void test_startup(void) {
    TEST_ASSERT_TRUE(startup_screen(true, true, true, true, false) == Startup::Boot);
    TEST_ASSERT_TRUE(startup_screen(false, false, false, false, false) == Startup::Pair);
    // The only rows that survive link loss are the owner's retained snapshot.
    TEST_ASSERT_TRUE(startup_screen(false, false, true, false, false) == Startup::Connect);
    TEST_ASSERT_TRUE(startup_screen(false, false, true, true, false) == Startup::Home);
    TEST_ASSERT_TRUE(startup_screen(false, false, false, true, false) == Startup::Pair);
    TEST_ASSERT_TRUE(startup_screen(false, true, true, false, false) == Startup::Read);
    TEST_ASSERT_TRUE(startup_screen(false, true, true, true, false) == Startup::Home);
    TEST_ASSERT_TRUE(startup_screen(false, false, true, false, true) == Startup::Home);
    TEST_ASSERT_FLOAT_WITHIN(.01f,.5f,startup_ease(450,900,.65,0,.35,1));
    TEST_ASSERT_TRUE(startup_ease(190,380,.3,1.55,.5,1) > 1.f);
    TEST_ASSERT_EQUAL_FLOAT(1.f,startup_ease(380,380,.3,1.55,.5,1));
}

// SensorLib swaps first and mirrors about max (480), not max-1.
// Reverse the old quadrant-2 trace to replay the same four physical presses.
struct TestTouch {
    bool swap = false, mirrorX = false, mirrorY = false;
    void setSwapXY(bool v) { swap = v; }
    void setMirrorXY(bool x, bool y) { mirrorX = x; mirrorY = y; }
    void read(uint16_t& x, uint16_t& y, int quadrant) const {
        if (swap) { uint16_t tmp=x; x=y; y=tmp; }
        if (mirrorX) x=480-x;
        if (mirrorY) y=480-y;
        glass_to_screen(&x, &y, quadrant);
    }
};

static void test_cst9220_owner_trace() {
    TestTouch touch;
    configure_touch_frame(touch);
    const uint16_t before[][2] = {{296,105},{326,333},{165,109},{130,341}};
    for(int i=0;i<4;++i) {
        uint16_t x=479-before[i][1], y=before[i][0]+1;
        touch.read(x,y,2);
        TEST_ASSERT_EQUAL(i,layout_tile_hit(x,y,4));
        TEST_ASSERT_EQUAL(before[i][1],x);
        TEST_ASSERT_EQUAL(478-before[i][0],y);
    }
}

static void test_touch_matches_drawn_tiles(){
    TestTouch touch;
    configure_touch_frame(touch);
    for(int n=2;n<=4;++n) {
        TEST_ASSERT_EQUAL(-1,layout_tile_hit(60,62,n));
        for(int i=0;i<n;++i) {
            auto t=layout_tile(i,n);
            uint16_t x=t.x+t.w/2,y=t.y+t.h/2;
            TEST_ASSERT_EQUAL(-1,layout_tile_hit(x,t.y,n));
            TEST_ASSERT_EQUAL(-1,layout_tile_hit(t.x,y,n));
            for(int q=0;q<4;++q){
                uint16_t px=q==0?x:q==1?479-y:q==2?479-x:y;
                uint16_t py=q==0?y:q==1?x:q==2?479-y:479-x;
                touch.read(px,py,q);
                TEST_ASSERT_EQUAL(i,layout_tile_hit(px,py,n));
            }
        }
    }
}

static void test_night_stack_drift_and_conditional_rows() {
    const auto* font = &font_styrene_132;
    const auto* date = &font_styrene_24;
    const NightSize time{layout_text_width(font, "12:58") + 6 + layout_text_width(date, "PM"), line_h(font)};
    const NightSize day{layout_text_width(date, "Wednesday, September 30"), line_h(date)};
    TEST_ASSERT_LESS_OR_EQUAL_INT(NIGHT_WIDTH, time.w);
    TEST_ASSERT_LESS_OR_EQUAL_INT(NIGHT_WIDTH, day.w);
    for (int hour = 1; hour <= 12; ++hour) {
        char hh[4];
        snprintf(hh, sizeof(hh), "%d", hour);
        for (int minute = 0; minute < 60; ++minute) {
            char mm[4];
            snprintf(mm, sizeof(mm), "%02d", minute);
            const int width = layout_text_width(font, hh) + layout_text_width(font, ":") +
                              layout_text_width(font, mm) + 6;
            for (const char* ap : {"AM", "PM"})
                TEST_ASSERT_LESS_OR_EQUAL_INT(NIGHT_WIDTH, width + layout_text_width(date, ap));
        }
    }
    for (auto wx : {NightSize{}, NightSize{255, day.h}, NightSize{NIGHT_WIDTH, day.h}}) {
        for (auto sig : {NightSize{}, NightSize{303, line_h(&font_styrene_20)}}) {
            for (int drift : {-6, 0, 6}) {
                for (int overlay : {0, 1, 2}) {
                    const auto s = layout_night(time, day, wx, sig, drift, drift, overlay == 1, overlay == 2);
                    TEST_ASSERT_GREATER_OR_EQUAL_INT(overlay == 1 ? 72 : 24, s.time);
                    TEST_ASSERT_EQUAL(s.time + time.h + 12, s.date);
                    TEST_ASSERT_EQUAL(s.date + day.h + (wx.h ? 28 : 0), s.weather);
                    TEST_ASSERT_EQUAL(s.weather + wx.h + (sig.h ? 16 : 0), s.signals);
                    TEST_ASSERT_LESS_OR_EQUAL_INT(overlay == 2 ? 306 : 456, s.signals + sig.h);
                    for (auto row : {time, day, wx, sig}) {
                        TEST_ASSERT_GREATER_OR_EQUAL_INT(24, s.center - row.w / 2);
                        TEST_ASSERT_LESS_OR_EQUAL_INT(456, s.center + (row.w + 1) / 2);
                    }
                    if (!overlay && !drift)
                        TEST_ASSERT_INT_WITHIN(1, 480, s.time + s.signals + sig.h);
                }
            }
        }
    }
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_night_stack_drift_and_conditional_rows);
    RUN_TEST(test_startup);
    RUN_TEST(test_cst9220_owner_trace);
    RUN_TEST(test_touch_matches_drawn_tiles);
    RUN_TEST(test_mini_tile_bounds);
    RUN_TEST(test_v2_480x480);
    RUN_TEST(test_header_slots);
    RUN_TEST(test_text_width);
    return UNITY_END();
}
