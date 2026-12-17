#pragma once
#include "startup_state.h"
#include <stdint.h>
#include <math.h>

// The clock and start screen cover the panel. A chat or detail owns the
// body below its header. Setup, OTA and confirmations always go straight on.
enum class Scene { Start, Home, Chat, Detail, Clock, Blocked };
inline bool sheet(Scene s) { return s == Scene::Chat || s == Scene::Detail; }
constexpr int SHEET_TOP = 72;
constexpr int SHEET_HEIGHT = 480 - SHEET_TOP;
inline float drawer(uint32_t t, uint32_t ms) {
    return startup_ease(int(t), ms, .32f, .72f, 0, 1);
}
inline float departure(uint32_t t, uint32_t ms) {
    return startup_ease(int(t), ms, .55f, 0, 1, .45f);
}
inline float sink(uint32_t t, uint32_t ms) {
    return startup_ease(int(t), ms, .23f, 1, .32f, 1);
}

struct Pull {
    int y0 = 0, anchor = 0, last = 0;
    uint32_t at = 0, moved = 0, sampled = 0;
    float velocity = 0;
    bool dragged = false;
    void start(int y, uint32_t now) {
        y0 = anchor = last = y;
        at = moved = sampled = now;
        velocity = 0;
        dragged = false;
    }
    void step(int y, uint32_t now) {
        if (abs(y - y0) > 6) dragged = true;
        const uint32_t previous = sampled;
        sampled = now;
        if (last == y) return;
        if (now - moved > 100 || (y - last) * (last - anchor) < 0) {
            anchor = last;
            at = previous;
        }
        if (now != at) velocity = float(y - anchor) / float(now - at);
        if (now - at >= 65) {
            at = now;
            anchor = y;
        }
        last = y;
        moved = now;
    }
    int offset() const {
        const int dy = last - y0;
        if (dy < 0) return 32 * dy / (96 - dy);
        return dy < SHEET_HEIGHT ? dy : SHEET_HEIGHT;
    }
    bool dismiss(uint32_t now) const {
        return !dragged || offset() * 4 >= SHEET_HEIGHT ||
               (offset() > 6 && now - moved <= 85 && velocity > .11f);
    }
};

// One composited frame. Scale and light apply to the lower layer only.
struct DepthFrame {
    int top = 0, radius = 0, offset = 0;
    int scale = 1000, light = 256, alpha = 256;
    bool clock = false;
};
struct DepthMove {
    Scene from, to;
    int begin = 0;
    bool spring = false;
    bool leaving() const { return sheet(from) && to == Scene::Home && !spring; }
    bool boot() const { return from == Scene::Start; }
    bool clock() const { return from == Scene::Clock || to == Scene::Clock; }
    uint32_t duration() const { return spring ? 320 : leaving() ? 320 : boot() ? 560 : clock() ? 460 : 500; }
    DepthFrame frame(uint32_t t) const {
        DepthFrame out;
        const int h = boot() || clock() ? 480 : SHEET_HEIGHT;
        out.top = 480 - h;
        const int ms = duration();
        const float f = drawer(t, ms);
        float behind = sink(t, boot() ? 460 : 400);
        if (clock()) {
            out.clock = true;
            out.offset = int(lroundf(40 * (1 - f)));
            out.alpha = int(lroundf(256 * f));
        } else if (spring) {
            const float u = t >= duration() ? 1 : float(t) / ms;
            out.offset = t >= duration() ? 0 : int(lroundf(begin * expf(-6*u) * cosf(6*u)));
            behind = 1 - fmaxf(0, float(out.offset) / h);
        } else if (leaving()) {
            const float leave = departure(t, ms);
            out.offset = begin + int(lroundf((h - begin) * leave));
            behind = (1 - fmaxf(0, float(begin) / h)) * (1 - sink(t, ms));
        } else {
            out.offset = int(lroundf(h * (1 - f)));
        }
        out.scale = 1000 - int(lroundf((boot() ? 100 : 60) * behind));
        out.light = 256 - int(lroundf((boot() ? 192 : clock() ? 256 : 179) * behind));
        out.radius = int(lroundf((boot() ? 40 : 36) * fmaxf(0, float(out.offset) / h)));
        return out;
    }
};

void depth_init();
bool depth_remember(int x, int y, int w, int h, const uint16_t* pixels);
void depth_tick(Scene scene);
bool depth_moving();
bool depth_busy();
bool depth_arriving();
bool depth_touch(bool pressed, int y, Scene scene);
Scene ui_scene();
bool depth_capture(uint16_t* dst);
void depth_home_changed();
bool ui_home_snapshot(uint16_t* dst);
