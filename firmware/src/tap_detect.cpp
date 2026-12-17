#include "tap_detect.h"

#include <math.h>

// The baseline follows the board's tilt within about 40 ms. The background
// rises within 150 ms of something going on and takes 1.5 s to fall back,
// so a beat that stopped a moment ago still counts as noise.
#define BASE_TC_MS    40.0f
#define BG_RISE_TC_MS 150.0f
#define BG_FALL_TC_MS 1500.0f
// Samples in a row under half the threshold that end a jolt.
#define SETTLE_SAMPLES 3

TapTuning tap_tuning_default(void) {
    // Tuned on the 2.16 on a desk: a finger tap on the casing peaks at 2-4 g
    // and rings for 20-35 ms; the board at rest sits under 0.03 g.
    TapTuning t;
    t.peak_g = 0.80f;
    t.bg_ratio = 6.0f;
    t.bg_max_g = 0.10f;
    t.max_width_ms = 60;
    t.quiet_tail_ms = 50;
    t.repeat_ms = 180;
    t.refractory_ms = 200;
    t.reject_hold_ms = 400;
    t.moved_g = 0.15f;
    t.min_sharp = 0.9f;
    return t;
}

// Adjust the minimum impulse only. Quiet, sharpness, motion and
// debounce rules still apply at every level, including picker repeats.
void tap_sensitivity(TapDetector* d, uint8_t level) {
    d->t.peak_g = level == 0 ? .60f : level == 2 ? 1.10f : tap_tuning_default().peak_g;
}

void tap_init(TapDetector* d, float sample_hz, TapTuning t) {
    *d = TapDetector{};
    d->t = t;
    d->fs = sample_hz > 1.0f ? sample_hz : 1.0f;
}

static uint32_t samples(const TapDetector* d, uint16_t ms) {
    return (uint32_t)((float)ms * d->fs / 1000.0f + 0.5f);
}

static uint16_t ms_of(const TapDetector* d, uint32_t samples) {
    return (uint16_t)((float)samples * 1000.0f / d->fs + 0.5f);
}

static void decide(TapDetector* d, bool tap, const char* why, TapJolt* ev) {
    if (ev) {
        ev->tap = tap;
        ev->peak_g = d->peak;
        ev->bg_g = d->bg_at_start;
        ev->width_ms = ms_of(d, d->settled - d->start);
        ev->sharp = d->peak > 0 ? d->jerk / d->peak : 0;
        ev->why = why;
    }
    d->state = 0;
    if (tap) {
        // A tap: the next may come `repeat_ms` after this one's strike (a
        // quick run of taps is the picker being used), not before (one tap's
        // ring-down is one tap).
        const uint32_t since = d->n - d->start;
        const uint32_t repeat = samples(d, d->t.repeat_ms);
        d->dead_left = repeat > since ? repeat - since : 0;
        d->after_tap = true;
    } else {
        // Not a tap: quiet first, and nothing counts for a while after.
        d->dead_left = samples(d, d->t.refractory_ms);
        // A knock during a hold must not start the same hold again.
        if (!d->hold_left) d->hold_left = samples(d, d->t.reject_hold_ms);
        d->after_tap = false;
    }
}

static void track_background(TapDetector* d, float m) {
    // The noise floor learns from quiet samples only: a tap (or a run of
    // them) never raises it; a speaker's steady hum under the threshold does.
    if (m > d->t.peak_g * 0.5f) return;
    const float tc = m > d->bg ? BG_RISE_TC_MS : BG_FALL_TC_MS;
    d->bg += (m - d->bg) * (1.0f - expf(-1000.0f / (tc * d->fs)));
}

bool tap_feed(TapDetector* d, float ax, float ay, float az, TapJolt* ev) {
    const float a[3] = {ax, ay, az};
    if (!d->primed) {
        for (int i = 0; i < 3; i++) d->base[i] = d->last[i] = a[i];
        d->primed = true;
    }
    float j2 = 0;
    for (int i = 0; i < 3; i++) {
        j2 += (a[i] - d->last[i]) * (a[i] - d->last[i]);
        d->last[i] = a[i];
    }
    const float jerk = sqrtf(j2);
    const float kb = 1.0f - expf(-1000.0f / (BASE_TC_MS * d->fs));
    float m2 = 0;
    float prev[3];
    for (int i = 0; i < 3; i++) {
        prev[i] = d->base[i];
        const float hp = a[i] - d->base[i];
        d->base[i] += hp * kb;
        m2 += hp * hp;
    }
    const float m = sqrtf(m2);
    d->m = m;
    d->jerk_now = jerk;
    d->n++;
    // Countdowns, not sample numbers, so nothing breaks when `n` wraps.
    const bool dead = d->dead_left > 0;
    const bool held = d->hold_left > 0;
    if (d->dead_left) d->dead_left--;
    if (d->hold_left) d->hold_left--;

    switch (d->state) {
    case 0: {
        // Lower only the onset while the picker is open. Keep the quiet,
        // motion and sharpness tests, and the ordinary tail threshold.
        const float thr = fmaxf(d->t.peak_g * (d->picking ? .68f : 1.f), d->t.bg_ratio * d->bg);
        if (dead) {
            // After a rejected jolt: not quiet yet, so the wait starts again.
            // After a tap the wait is fixed, and its ring-down isn't
            // background.
            if (!d->after_tap) {
                if (m > thr * 0.5f) d->dead_left = samples(d, d->t.refractory_ms);
                track_background(d, m);
            }
            return false;
        }
        if (m > thr) {
            d->state = 1;
            d->start = d->n;
            d->peak = m;
            d->bg_at_start = d->bg;
            d->thr = fmaxf(thr, d->t.peak_g);
            d->below = 0;
            // Sharpness is the ring after the onset (any jolt can start
            // abruptly; a knock rings fast).
            d->jerk = 0;
            // The readings before it, to tell a knock from a move.
            for (int i = 0; i < 3; i++) d->before[i] = prev[i];
            // Too much going on under it (a speaker), or just now (a beat
            // that wasn't a tap): not a tap, and no waiting for it to end.
            const bool noisy = d->bg > d->t.bg_max_g;
            if (noisy || held) {
                d->settled = d->n;
                decide(d, false, noisy ? "noisy" : "after noise", ev);
            }
            return false;
        }
        track_background(d, m);
        return false;
    }
    case 1:
        if (m > d->peak) d->peak = m;
        if (jerk > d->jerk) d->jerk = jerk;
        if (m < d->thr * 0.5f) {
            if (++d->below >= SETTLE_SAMPLES) {
                d->settled = d->n - SETTLE_SAMPLES;
                if (d->settled - d->start > samples(d, d->t.max_width_ms)) {
                    decide(d, false, "long", ev);
                } else {
                    d->state = 2;
                }
            }
        } else {
            d->below = 0;
            // Still going well past a tap's length: moved, shaken, or a note.
            if (d->n - d->start > 3 * samples(d, d->t.max_width_ms)) {
                d->settled = d->n;
                decide(d, false, "long", ev);
            }
        }
        return false;
    case 2:
        // The casing rings back up: still the same knock.
        if (m > d->thr * 0.5f) {
            d->state = 1;
            d->below = 0;
            if (m > d->peak) d->peak = m;
            if (jerk > d->jerk) d->jerk = jerk;
            return false;
        }
        if (d->n - d->settled >= samples(d, d->t.quiet_tail_ms)) {
            if (d->jerk < d->t.min_sharp * d->peak) {
                decide(d, false, "dull", ev);
                return false;
            }
            float moved2 = 0;
            for (int i = 0; i < 3; i++) moved2 += (a[i] - d->before[i]) * (a[i] - d->before[i]);
            if (sqrtf(moved2) > d->t.moved_g) {
                decide(d, false, "moved", ev);
                return false;
            }
            decide(d, true, "tap", ev);
            return true;
        }
        return false;
    }
    return false;
}
