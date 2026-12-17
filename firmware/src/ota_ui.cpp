#include "ota_ui.h"

#include <stdio.h>
#include <lvgl.h>

#include "hal/board_caps.h"
#include "build_info.h"
#include "mini_draw.h"
#include "mini_start.h"
#include "theme.h"

static lv_obj_t* panel = nullptr;
static int shown_phase = -1;   // none yet
static int shown_pct = -1;
static int last_pct = 0;
static bool tapped = false;

static void on_click(lv_event_t* e) {
    (void)e;
    if (shown_phase == OTA_UI_CONFIRM) tapped = true;
}

// Version 1 of BEGIN sends only the environment, length and hash.
// Label the installed version explicitly instead of guessing the target.
static void draw_update(lv_event_t* e) {
    auto g = lv_event_get_layer(e);
    char value[64];
    if (shown_phase == OTA_UI_CONFIRM) {
        mini_mark(g,74,108);
        word(g,0,208,FONT(36),THEME_TEXT,"Install the update?",480);
        word(g,0,265,FONT(20),THEME_DIM,"Installed: " CLAWD_VERSION,480);
        word(g,0,342,FONT(24),THEME_TEXT,"Tap the screen to install",480);
        snprintf(value,sizeof(value),"or wait %d s to skip",shown_pct);
        word(g,0,380,FONT(18),THEME_DIM,value,480);
        return;
    }
    mini_mark(g,84,108);
    const bool failed = shown_phase == OTA_UI_FAILED;
    const char* title_text = failed ? "Update stopped" : shown_phase == OTA_UI_VERIFYING ? "Checking" :
        shown_phase == OTA_UI_RESTARTING ? "Restarting" : "Updating";
    word(g,0,216,FONT(36),failed ? THEME_RED : THEME_TEXT,title_text,480);
    snprintf(value,sizeof(value),"%d%%",shown_pct);
    word(g,0,270,FONT(48),THEME_TEXT,value,480);
    box(g,120,348,240,5,hair(),3);
    box(g,120,348,240*shown_pct/100,5,failed ? THEME_RED : THEME_TEXT,3);
    if (!failed) word(g,0,416,FONT(16),THEME_DIM,"Keep the board plugged in",480);
}

// Built on first use, so it lands above the screensaver face (also on the
// top layer) and costs nothing on a board that never updates.
static void build(void) {
    const BoardCaps& caps = board_caps();
    panel = lv_obj_create(lv_layer_top());
    lv_obj_remove_style_all(panel);
    lv_obj_set_size(panel, caps.width, caps.height);
    lv_obj_set_style_bg_color(panel, THEME_BG, 0);
    lv_obj_set_style_bg_opa(panel, LV_OPA_COVER, 0);
    // Taps land here, not on the meters underneath; on the confirmation they
    // allow the update. Clawd's director listens on the touch input itself,
    // so it skips taps while this is up (clawd_director.cpp, indev_cb).
    lv_obj_add_flag(panel, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(panel, on_click, LV_EVENT_CLICKED, nullptr);
    lv_obj_clear_flag(panel, LV_OBJ_FLAG_SCROLLABLE);

    lv_obj_add_event_cb(panel, draw_update, LV_EVENT_DRAW_MAIN, nullptr);
}

void ota_ui_show(OtaUiPhase phase, int pct) {
    if (pct < 0) pct = 0;
    if (pct > 100) pct = 100;
    if (!panel) build();
        if (lv_obj_has_flag(panel, LV_OBJ_FLAG_HIDDEN) || shown_phase != (int)phase) {
            lv_obj_clear_flag(panel, LV_OBJ_FLAG_HIDDEN);
            lv_obj_move_foreground(panel);
            lv_obj_set_style_bg_color(panel, THEME_BG, 0);
            if (phase == OTA_UI_CONFIRM) {
                tapped = false;
                last_pct = 0;
            }
            shown_phase = phase;
            shown_pct = -1;
        }
        if (phase == OTA_UI_RECEIVING) last_pct = pct;
        if (phase == OTA_UI_FAILED) pct = last_pct;
        if (shown_pct != pct) {
            shown_pct = pct;
            lv_obj_invalidate(panel);
        }
}

bool ota_ui_take_tap(void) {
    const bool t = tapped;
    tapped = false;
    return t;
}

void ota_ui_hide(void) {
    if (panel) lv_obj_add_flag(panel, LV_OBJ_FLAG_HIDDEN);
}

bool ota_ui_visible(void) {
    return panel && !lv_obj_has_flag(panel, LV_OBJ_FLAG_HIDDEN);
}

void ota_ui_tick(void) {
    if (!ota_ui_visible()) return;
    lv_obj_t* top = lv_obj_get_parent(panel);
    if (lv_obj_get_index(panel) != (int32_t)lv_obj_get_child_count(top) - 1) lv_obj_move_foreground(panel);
}
