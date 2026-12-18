#include "mini_start.h"
#include "depth.h"
#include <Arduino.h>
#include <math.h>
#include "mini_draw.h"
#include "layout.h"
#include "startup_state.h"
#include "ui.h"
#include "wifi_link.h"

static lv_obj_t* panel;
static Startup screen = Startup::Boot, preview = Startup::Home;
static uint32_t start_ms, painted, phase_ms;
static bool booting = true;

// Clockwise from (72,40). The last stage punches the exact same circular
// gap through both ends as the package icon, including the curved corner.
void mini_mark(lv_layer_t* g, int top, int size, float progress, float scale, int opacity) {
    float k = size / 100.f;
    auto x = [=](float v) { return int(lroundf(240 + (v - 50) * k)); };
    auto y = [=](float v) { return int(lroundf(top + v * k)); };
    const int width = lroundf(7 * k);
    const float quarter = 11 * 1.57079633f;
    float left = progress * (88 + 4 * quarter);
    auto line = [&](int a, int b, int dx, int dy) {
        int length = abs(dx) + abs(dy);
        if (left > 0) {
            float p = fminf(1, left / length);
            stroke(g, x(a), y(b), x(a + p * dx), y(b + p * dy), THEME_TEXT, width);
        }
        left -= length;
    };
    auto arc = [&](int a, int b, int at) {
        if (left > 0) {
            lv_draw_arc_dsc_t d;
            lv_draw_arc_dsc_init(&d);
            d.center = {x(a), y(b)};
            d.width = width;
            d.radius = lroundf(11 * k + width * .5f);
            d.start_angle = at;
            d.end_angle = at + int(90 * fminf(1, left / quarter));
            d.color = THEME_TEXT;
            if (d.end_angle > d.start_angle)
                lv_draw_arc(g, &d);
        }
        left -= quarter;
    };
    if (progress >= 1.f) {
        // One continuous outline at rest, without seams between primitives.
        int half = lroundf(25.5f * k);
        box(g, 240 - half, y(50) - half, 2 * half, 2 * half, THEME_TEXT, lroundf(14.5f * k));
        half -= width;
        box(g, 240 - half, y(50) - half, 2 * half, 2 * half, THEME_BG, lroundf(14.5f * k) - width);
    } else {
        line(72, 40, 0, 21);
        arc(61, 61, 0);
        line(61, 72, -22, 0);
        arc(39, 61, 90);
        line(28, 61, 0, -22);
        arc(39, 39, 180);
        line(39, 28, 22, 0);
        arc(61, 39, 270);
    }
    auto dot = [&](float r, lv_color_t c, int alpha) {
        int radius = lroundf(k * r);
        if (radius)
            box(g, x(69) - radius, y(31) - radius, 2 * radius, 2 * radius, c, radius, alpha);
    };
    dot(13.5f, THEME_BG, 255);
    dot(8.5f * scale, THEME_TEXT, opacity);
}

static bool arriving, live_link;
static uint32_t arrived_at, pulse_ms;
static void draw(lv_event_t* e) {
    auto g = lv_event_get_layer(e);
    const int ms = phase_ms > 2500 ? 2500 : int(phase_ms);
    const bool boot = screen == Startup::Boot;
    const int t = (phase_ms - 1550u) % 1800;
    const float breath = boot ? 0 : startup_ease(t <= 900 ? t : 1800-t,900,.42,0,.58,1);
    const float pop = arriving && pulse_ms < 350 ? sinf(pulse_ms * .008976f) : 0;
    mini_mark(g,92,170, startup_ease(ms-200,900,.65,0,.35,1),
        boot ? startup_ease(ms-1050,380,.3,1.55,.5,1) : arriving ? 1+.25f*pop : 1-.28f*breath,
        arriving ? 255 : 255-int(127*breath));
    float p = startup_ease(ms-1350,450,.2,.7,.2,1);
    if (p > 0) word(g,0,279+lroundf(6*(1-p)),FONT(28),lv_color_mix(THEME_TEXT,THEME_DIM,int(255*p)),
                     "Mini Display",480);
    if (boot || ms < 1700) return;
    const bool pair = screen == Startup::Pair;
    const lv_color_t ink = THEME_DIM;
    word(g,0,330,FONT(22),ink,pair ? "Ready to pair" : screen == Startup::Read ?
         "Reading your usage" : saved_link()==3 ? "Connecting over USB..." :
         saved_link()==2 ? "Connecting over Wi-Fi..." : saved_link()==1 ?
         "Connecting over Bluetooth..." : "Connecting to your Mac",480);
    if (pair) word(g,0,362,FONT(18),ink,"Open Mini Display on your Mac",480);
    char link[64];
    const int route = displayed_link();
    if (wifi_online()) snprintf(link,sizeof(link),"Over Wi-Fi  /  %.26s",wifi_network());
    else snprintf(link, sizeof(link), "Connecting over Wi-Fi...");
    word(g,0,426,FONT(16),ink,
         pair ? "Board name: Mini Display" : route==3 ? "Over USB cable" : route==2 ? link : live_link ? "Over Bluetooth" : "Waiting for a connection",480);
}

void mini_start_repaint() {
    if (panel) {
        lv_obj_set_style_bg_color(panel, THEME_BG, 0);
        lv_obj_invalidate(panel);
    }
}

void mini_start_build(lv_obj_t* scr) {
    panel = lv_obj_create(scr);
    lv_obj_remove_style_all(panel);
    lv_obj_set_size(panel, 480, 480);
    lv_obj_clear_flag(panel, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_bg_opa(panel, LV_OPA_COVER, 0);
    mini_start_repaint();
    lv_obj_add_event_cb(panel, draw, LV_EVENT_DRAW_MAIN, nullptr);
    start_ms = millis();
}

void mini_start_preview(const char* mode) {
    preview = !strcmp(mode, "pair")      ? Startup::Pair
              : !strcmp(mode, "connect") ? Startup::Connect
              : !strcmp(mode, "read")    ? Startup::Read
              : !strcmp(mode, "boot")    ? Startup::Boot
                                         : Startup::Home;
}

void mini_start_tick(uint32_t now, bool linked, bool data, bool overlay) {
    if (!panel)
        return;
    const uint32_t age = now - start_ms;
    if (age >= 1700) booting = false;
    static int last_wifi = 0;
    const int wireless = displayed_link() + (wifi_online() ? 4 : 0);
    // A handoff needn't change the screen at all. The normal breathing
    // animation only invalidates the dot, leaving the old footer behind.
    if (wireless != last_wifi || live_link != linked) {
        last_wifi = wireless;
        lv_obj_invalidate(panel);
    }
    live_link = linked;
    const bool own = ble_has_owner() || *wifi_network();
    Startup next = preview != Startup::Home ? preview :
        overlay ? Startup::Home : startup_screen(booting,linked,own,data, false);
    phase_ms = preview == Startup::Boot ? 1800 : preview != Startup::Home ? 2500 : age;
    // Pulse once before handing both frames to the compositor. Never cover OTA or
    // a user action, and abort an arrival if the link drops mid-pulse.
    if (!overlay && preview==Startup::Home && next==Startup::Home && screen!=Startup::Home && data) {
        if (!arriving) {
            arrived_at = now;
            arriving = true;
        }
        if (age < 2500) arrived_at = now;
        pulse_ms = now-arrived_at;
        if (pulse_ms<350) next=Startup::Read;
    } else {
        arriving = false;
    }
    if (next != screen) {
        screen = next;
        if (screen == Startup::Home)
            lv_obj_add_flag(panel, LV_OBJ_FLAG_HIDDEN);
        else {
            lv_obj_clear_flag(panel, LV_OBJ_FLAG_HIDDEN);
            lv_obj_invalidate(panel);
        }
    }
    if (screen == Startup::Home)
        return;
    if (lv_obj_get_index(panel) + 1 != (int)lv_obj_get_child_count(lv_obj_get_parent(panel)))
        lv_obj_move_foreground(panel);
    if (now - painted < 33)
        return;
    if (screen != Startup::Home) {
        // Only the mark and name animate. Do not flush the whole panel on each breath.
        lv_area_t area = phase_ms < 2200 ? lv_area_t{0,110,479,460} : lv_area_t{240,116,309,177};
        lv_obj_invalidate_area(panel,&area);
    }
    painted = now;
}

bool startup_visible() { return panel && screen != Startup::Home; }
bool startup_finished(){return panel && !startup_visible() && !booting && !arriving && !depth_arriving();}
