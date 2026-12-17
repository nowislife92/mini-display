#include "depth.h"
#include "board_v2_run.h"
#include "clawd_director.h"
#include "hal/display_hal.h"
#include "perf.h"
#include "ui_v2.h"
#include <Arduino.h>
#include <esp_heap_caps.h>
#include <string.h>

#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC optimize("O3")
#endif

namespace {
constexpr int W = 480, H = 480, BYTES = W * H * 2;
uint16_t *live, *prior;
Scene current = Scene::Blocked, grabbed = Scene::Blocked;
DepthMove move{Scene::Blocked, Scene::Blocked};
DepthFrame frame;
PerfWindow window;
uint32_t started, painted;
bool playing, tracking, paused, finger, swallow;
bool needs_home;
char grabbed_ids[CHAT_MAX][CHAT_ID_LEN + 1];
bool intro_ok;
uint32_t intro_us;
void stop();
int release_offset;
Pull pull;
int16_t source_x[W];

void pause_refresh(bool pause) {
    if (paused == pause) return;
    paused = pause;
    lv_timer_t* refresh = lv_display_get_refr_timer(lv_display_get_default());
    // LVGL resumes its refresh timer on invalidation. Keep its animation,
    // events and input running but coalesce redraws until the sheet settles.
    lv_display_enable_invalidation(lv_display_get_default(), !pause);
    if (pause) {
        lv_timer_pause(refresh);
    } else {
        lv_timer_resume(refresh);
        lv_obj_invalidate(lv_screen_active());
    }
}

// Separate green from red/blue. Five fractional bits are enough for RGB565.
inline uint16_t shade(uint32_t color, int steps) {
    constexpr uint32_t mask = 0x07e0f81fu;
    const uint32_t channels = (color | color << 16) & mask;
    const uint32_t mixed = ((channels * steps) >> 5) & mask;
    return uint16_t(mixed | (mixed >> 16));
}

inline uint16_t mix565(uint32_t a, uint32_t b, int low, int high) {
    // The two weights total at most 32. Combining before the shift also
    // avoids losing a bit of precision on each side of a crossfade.
    constexpr uint32_t mask = 0x07e0f81fu;
    a = (a | (a << 16)) & mask;
    b = (b | (b << 16)) & mask;
    const uint32_t packed = ((a * low + b * high) >> 5) & mask;
    return uint16_t(packed | packed >> 16);
}

void header(uint16_t* out, int y) {
    const uint16_t* a = prior + y * W;
    const uint16_t* b = live + y * W;
    if (move.spring || (move.from == Scene::Chat) == (move.to == Scene::Chat)) {
        memcpy(out, b, W * 2);
        return;
    }
    // Keep a single copy of the mascot while the status fades between
    // the two header layouts. Its position follows the moving sheet.
    const bool arriving = move.to == Scene::Chat;
    const int distance = frame.offset < 0 ? 0 : frame.offset > SHEET_HEIGHT ? SHEET_HEIGHT : frame.offset;
    const int k = (arriving ? SHEET_HEIGHT - distance : distance) * 32 / SHEET_HEIGHT;
    const auto* home = arriving ? a : b;
    const auto* chat = arriving ? b : a;
    const int x0 = 258 - 62 * k / 32;
    // Clock text uses two different sizes. Keep one sharp clock instead
    // of blending two sets of digits together, and fully fade out the pill
    // before the longer waiting text can overlap it.
    memcpy(out, k < 12 ? home : chat, 196 * 2);
    const int old_weight = k < 16 ? 32 - 2*k : 0;
    const int new_weight = k > 16 ? 2*k - 32 : 0;
    for (int x = 196; x < W; ++x) {
        if (x >= x0 && x < x0 + 56)
            out[x] = chat[x - x0 + 196];
        else {
            uint16_t h = x >= 258 && x < 314 ? home[0] : home[x];
            uint16_t c = x >= 196 && x < 252 ? chat[0] : chat[x];
            const int base = 32 - old_weight - new_weight;
            out[x] = shade(h, old_weight) + shade(c, new_weight) + shade(chat[0], base);
        }
    }
}

void rows(int first, int count, uint16_t* out, void*) {
    const auto* lower = move.leaving() ? live : prior;
    const auto* upper = move.leaving() ? prior : live;
    const int center = (frame.top + H) / 2;
    const int alpha = frame.alpha >> 3;
    const int dim = frame.light >> 3;
    const int steps = dim * (32 - alpha) >> 5;
    for (int y = first; y < first + count; ++y, out += W) {
        if (y < frame.top) {
            header(out, y);
            continue;
        }
        const int sy = y - frame.offset;
        const auto* front = sy >= frame.top && sy < H ? upper + sy * W : nullptr;
        int inset = W / 2;
        if (front && alpha == 32) {
            const int r = frame.radius;
            const int dy = r - (sy - frame.top);
            inset = dy <= 0 ? 0 : r - int(sqrtf(float(r*r - dy*dy)));
            memcpy(out + inset, front + inset, (W - 2 * inset) * 2);
            if (!inset) continue;
        }
        const int by = center + (y - center) * 1000 / frame.scale;
        const auto* back = by >= frame.top && by < H && dim ? lower + by * W : nullptr;
        if (!back && !front) {
            memset(out, 0, W * 2);
            continue;
        }
        if (!front && dim == 32 && frame.scale == 1000) {
            memcpy(out, back, W * 2);
            continue;
        }
        if (front && alpha < 32) {
            // The night clock has a black background. Skip both the
            // lower-layer read and the multiply as soon as it fades out.
            if (!steps || !back) {
                for (int x = 0; x < W; ++x) {
                    const auto c = front[x];
                    out[x] = c ? shade(c, alpha) : 0;
                }
            } else {
                for (int x = 0; x < W; ++x) {
                    const int bx = source_x[x];
                    out[x] = mix565(bx >= 0 ? back[bx] : 0, front[x], steps, alpha);
                }
            }
        } else {
            for (int x = 0; x < W; ++x) {
                if (x == inset) x = W - inset;
                const int bx = source_x[x];
                const auto c = back && bx >= 0 ? back[bx] : 0;
                out[x] = c ? shade(c, dim) : 0;
            }
        }
    }
}

// Begin sinking the outgoing screen during the target snapshot. No LVGL
// calls on the worker, and no reading the destination surface until joined.
void first_rows(int first, int count, uint16_t* out, void*) {
    const auto* ptr = live + first * W;
    const bool exit = move.leaving();
    const int top = move.boot() || move.clock() ? 0 : SHEET_TOP;
    for (int y = first; y < first + count; ++y, ptr += W, out += W) {
        if (y < top) {
            memcpy(out, ptr, W * 2);
        } else if (exit) {
            if (y == top) memset(out, 0, W * 2);
            else memcpy(out, ptr - W, W * 2);
        } else {
            for (int x = 0; x < W; ++x) {
                const auto color = ptr[x];
                out[x] = color ? shade(color, 29) : 0;
            }
        }
    }
}
void intro() {
    const auto before = micros();
    intro_ok = display_hal_frame(first_rows, nullptr);
    intro_us = micros() - before;
}

void paint(DepthFrame next) {
    const uint32_t start = micros();
    painted = millis();
    frame = next;
    for (int x = 0; x < W; ++x) {
        const int bx = W/2 + (x - W/2) * 1000 / frame.scale;
        source_x[x] = bx >= 0 && bx < W ? bx : -1;
    }
    if (!display_hal_frame(rows, nullptr)) {
        Serial.println("Display: frame interrupted, resuming direct refresh");
        swallow = finger;
        stop();
        return;
    }
    if (playing) perf_composite(micros() - start);
}

void stop() {
    if (playing) perf_end(window);
    playing = tracking = false;
    pause_refresh(false);
}

bool snapshot(uint16_t* dst) {
    lv_draw_buf_t buf;
    lv_obj_t* root = lv_screen_active();
    lv_obj_update_layout(root);
    lv_draw_buf_init(&buf, W, H, LV_COLOR_FORMAT_RGB565, W*2, dst, BYTES);
    return lv_snapshot_take_to_draw_buf(root, LV_COLOR_FORMAT_RGB565, &buf) == LV_RESULT_OK;
}

void start(DepthMove next) {
    pause_refresh(true);
    if (playing) perf_end(window);
    playing = true;
    move = next;
    window = move.boot() ? PERF_ARRIVAL : move.clock() ? PERF_CLOCK :
             (move.from == Scene::Chat || move.to == Scene::Chat) ? PERF_CHAT : PERF_DETAIL;
    started = millis();
    painted = started - 20;
    perf_begin(window);
}
} // namespace

void depth_init() {
    // Layout requests can resume the refresh timer even without a new
    // invalid rectangle. Never draw a second, hidden LVGL frame during DMA.
    lv_display_add_event_cb(lv_display_get_default(), [](lv_event_t*) {
        if (paused) lv_timer_pause(lv_display_get_refr_timer(lv_display_get_default()));
    }, LV_EVENT_REFR_REQUEST, nullptr);
    live = (uint16_t*)heap_caps_malloc(BYTES, MALLOC_CAP_SPIRAM);
    prior = (uint16_t*)heap_caps_malloc(BYTES, MALLOC_CAP_SPIRAM);
    if (!live || !prior) {
        heap_caps_free(live);
        heap_caps_free(prior);
        live = prior = nullptr;
        Serial.println("Display: no frame cache, using direct refresh");
        return;
    }
    memset(live, 0, BYTES);
    memset(prior, 0, BYTES);
}

bool depth_remember(int x, int y, int w, int h, const uint16_t* pixels) {
    if (!live) return true;
    if (paused) return false;
    // An input callback may have changed scenes in this same LVGL pass.
    // Don't flash its final state before the first animation frame.
    const Scene target = ui_scene();
    if (target != current && current != Scene::Blocked && target != Scene::Blocked) return false;
    for (int j = 0; j < h; ++j)
        memcpy(live + W*(y+j) + x, pixels + j*w, w*2);
    return true;
}

void depth_home_changed() { needs_home = true; }
bool depth_moving() { return playing; }
bool depth_busy() { return playing || tracking; }
bool depth_arriving() { return playing && move.boot(); }
bool depth_capture(uint16_t* dst) {
    if (!paused) return false;
    rows(0, H, dst, nullptr);
    return true;
}

void depth_tick(Scene scene) {
    if (!live) return;
    if (current != scene) {
        const auto old = current;
        current = scene;
        if (tracking) {
            tracking = false;
            swallow = true;
        }
        if (scene == Scene::Blocked || old == Scene::Blocked || scene == Scene::Start) {
            stop();
            lv_obj_invalidate(lv_screen_active());
            release_offset = 0;
            return;
        }

        const uint32_t before = micros();
        const bool interrupted = playing;
        const bool restore_tiles = scene == Scene::Home && old == Scene::Detail && !needs_home && !interrupted;
        needs_home = old != Scene::Home || interrupted;
        const DepthMove previous_move = move;
        start({old, scene, release_offset});
        // Freeze a running transition exactly where it was interrupted.
        // Only a retarget needs a third surface.
        uint16_t* middle = nullptr;
        if (interrupted) {
            middle = (uint16_t*)heap_caps_malloc(BYTES, MALLOC_CAP_SPIRAM);
            if (middle) {
                const auto next = move;
                move = previous_move;
                rows(0, H, middle, nullptr);
                move = next;
            }
        }
        const bool first = !interrupted && !restore_tiles && !release_offset && board_parallel(intro);
        const bool valid = restore_tiles || snapshot(prior);
        perf_phase(P_PREP, before);
        if (first) {
            board_join();
            if (intro_ok) perf_composite(intro_us);
        }
        if (!valid) {
            heap_caps_free(middle);
            stop();
            lv_obj_invalidate(lv_screen_active());
            release_offset = 0;
            return;
        }
        uint16_t* previous = live;
        live = prior;
        prior = middle ? middle : previous;
        if (middle) heap_caps_free(previous);
        release_offset = 0;
        if (first && intro_ok) {
            // This first frame has already reached the glass. The next
            // frame uses the complete target at the original time origin.
            frame = move.frame(0);
            painted = started;
            return;
        }
    }
    if (tracking && pull.dragged) {
        if (!paused || frame.offset != pull.offset()) {
            pause_refresh(true);
            if (needs_home) {
                if (!ui_home_snapshot(prior)) memset(prior, 0, BYTES);
                needs_home = false;
            }
            move = {Scene::Home, grabbed, pull.offset(), true};
            paint(move.frame(0));
        }
    } else if (playing) {
        const uint32_t now = millis();
        if (now - painted < 15) return;
        const uint32_t t = now - started;
        paint(move.frame(t));
        if (t >= move.duration()) stop();
    }
}

bool depth_touch(bool pressed, int y, Scene scene) {
    const bool down = pressed && !finger;
    finger = pressed;
    if (down && playing) swallow = true;
    if (swallow) {
        swallow = pressed;
        return true;
    }
    if (down && live && scene == current && sheet(scene) && director_room() != ROOM_FACE) {
        tracking = true;
        grabbed = scene;
        if (scene == Scene::Chat) {
            memset(grabbed_ids, 0, sizeof(grabbed_ids));
            ui_v2_visible_ids(grabbed_ids);
        }
        pull.start(y, millis());
    }
    if (!tracking) return false;
    if (grabbed == Scene::Chat) {
        char ids[CHAT_MAX][CHAT_ID_LEN + 1] = {};
        ui_v2_visible_ids(ids);
        if (memcmp(ids, grabbed_ids, sizeof(ids))) {
            stop();
            swallow = pressed;
            return true;
        }
    }
    if (pressed) {
        pull.step(y, millis());
        return true;
    }
    tracking = false;
    if (scene == grabbed && pull.dismiss(millis())) {
        if (scene == Scene::Chat && ui_v2_chats_visible()) v2_hide_or_night();
        if (scene == Scene::Detail) ui_v2_detail_tap(0, 0);
    }
    if (ui_scene() != grabbed) {
        release_offset = pull.dragged ? pull.offset() : 0;
    } else if (pull.dragged) {
        start({Scene::Home, grabbed, pull.offset(), true});
    }
    return true;
}
