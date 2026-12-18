// The only root is the 480x480 Mini Display scene. Put overlays above the
// performer and keep them attached for the lifetime of the display.
#include "ui.h"
#include "board_v2_run.h"
#include "wifi_link.h"
#include "performer.h"
#include "mascot.h"
#include "clawd_anim.h"
#include "clawd_policy.h"
#include "layout.h"
#include "ui_v2.h"
#include "theme.h"
#include <Arduino.h>
#include <time.h>
#include <lvgl.h>

static Layout L;
static int64_t clock_base_epoch;
static uint32_t clock_base_ms;
static int clock_fmt;
bool ui_clock_text(char hm[6], char ampm[3]) {
    if (clock_base_epoch <= 0) return false;
    const time_t cur = (time_t)(clock_base_epoch + (lv_tick_get() - clock_base_ms) / 1000);
    struct tm tmv;
    gmtime_r(&cur, &tmv);   // the epoch is local wall-clock time already
    if (clock_fmt == 12) {
        const int h12 = tmv.tm_hour % 12 == 0 ? 12 : tmv.tm_hour % 12;
        snprintf(hm, 6, "%d:%02d", h12, tmv.tm_min);
        snprintf(ampm, 3, "%s", tmv.tm_hour < 12 ? "AM" : "PM");
    } else {
        snprintf(hm, 6, "%02d:%02d", tmv.tm_hour, tmv.tm_min);
        ampm[0] = '\0';
    }
    return true;
}

bool ui_clock_local(int64_t* epoch_local, int* fmt) {
    if (clock_base_epoch <= 0) {
        *fmt = v2_clock_prefs().fmt;
        if (!wifi_clock_valid()) return false;
        const time_t utc = time(nullptr);
        struct tm local = {}, gmt = {};
        if (!localtime_r(&utc, &local) || !gmtime_r(&utc, &gmt)) return false;
        // ESP newlib lacks tm_gmtoff. Local and UTC dates differ by at
        // most one day, including across New Year.
        const int delta = local.tm_year != gmt.tm_year ? local.tm_year - gmt.tm_year
                                                      : local.tm_yday - gmt.tm_yday;
        *epoch_local = int64_t(utc) + delta * 86400 + (local.tm_hour - gmt.tm_hour) * 3600
                       + (local.tm_min - gmt.tm_min) * 60;
        return true;
    }
    *epoch_local = (int64_t)clock_base_epoch + (lv_tick_get() - clock_base_ms) / 1000;
    *fmt = clock_fmt;
    return true;
}


void ui_init() {
    L=layout_compute({480,480,false});
    auto* scr=lv_screen_active();
    lv_obj_set_style_bg_color(scr, THEME_BG, 0);
    lv_obj_set_style_bg_opa(scr, LV_OPA_COVER, 0);
    lv_obj_clear_flag(scr, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_scrollbar_mode(scr, LV_SCROLLBAR_MODE_OFF);
    ui_v2_build(scr, scr, L);
    const auto* jump=clawd_anim("jumping happy");
    const int feet=jump?corner_seat_feet(52,jump->h*2,L.v2_row[0].y-4,2):52;
    mascot_create(scr,L.v2_clawd.x,feet,2);
    performer_init(scr,464);
    ui_v2_build_overlays(scr);
}
void ui_apply_theme(){
    lv_obj_set_style_bg_color(lv_screen_active(),THEME_BG,0);
    ui_v2_apply_theme();
}
void ui_update(const UsageData* data){
    if (!data->valid) return;
    clock_base_epoch=data->clock_epoch;
    clock_base_ms=lv_tick_get();
    clock_fmt=data->clock_fmt;
}
bool ui_meters_live(){return ui_v2_home_ready();}
