#pragma once
// Taps on the casing, from accelerometer samples (pure, native
// `test_tap_detect`). A tap is a sharp, short jolt on a quiet background
// that dies away at once:
//   - the samples are high-passed (a slow baseline per axis takes out
//     gravity and tilting), and the jolt's size is the high-passed vector's
//     length, so the board's orientation doesn't matter;
//   - it must stand out: past `peak_g` and `bg_ratio` times the background
//     (a slow average of the high-passed size), and the background itself
//     must be under `bg_max_g` (a speaker playing under the board keeps it
//     up, so nothing counts as a tap then). The background learns from
//     quiet samples only, so a run of taps never raises it;
//   - it must be short (`max_width_ms` above half the threshold: lifting or
//     moving the board is longer) and followed by `quiet_tail_ms` of quiet
//     (the casing ringing back up is the same knock, and counts in its
//     length);
//   - it must be sharp: after its first sample, its biggest change from
//     one sample to the next is at least `min_sharp` of its peak (a knock on
//     the casing rings at a few hundred hertz; a bass note is smooth);
//   - it must leave the board where it was: a lift, a move or a knock over
//     is a step in the readings, so a jolt whose readings after it differ
//     from those before by `moved_g` isn't a tap;
//   - after a tap, the next can come `repeat_ms` after its strike (quick
//     taps move the picker on; one tap's ring-down is still one tap);
//   - after a jolt that wasn't a tap, nothing counts until there has been
//     `refractory_ms` of quiet, nor for `reject_hold_ms` (music: one beat
//     rejected keeps the next from counting).
// Callers add their own vetoes (a touch, a button press, the board's own
// chime) on top.
#include <stdint.h>

struct TapTuning {
    float    peak_g;          // the jolt's least size
    float    bg_ratio;        // and how far over the background
    float    bg_max_g;        // a background above this: no taps at all
    uint16_t max_width_ms;    // the longest jolt that's a tap
    uint16_t quiet_tail_ms;   // quiet needed after it
    uint16_t repeat_ms;       // from one tap's strike to the next tap's, at least
    uint16_t refractory_ms;   // quiet needed after a rejected jolt
    uint16_t reject_hold_ms;  // no taps this long after a rejected jolt
    float    moved_g;         // the readings' change that means it moved
    float    min_sharp;       // least sample-to-sample change, of the peak
};

TapTuning tap_tuning_default(void);

// What the detector made of a jolt, for tuning (serial `taps on`).
struct TapJolt {
    bool     tap;       // counted
    float    peak_g;
    float    bg_g;      // the background when it began
    uint16_t width_ms;
    float    sharp;     // biggest sample-to-sample change over the peak
    const char* why;    // "tap", "noisy", "after noise", "long", "dull", "moved"
};

struct TapDetector {
    TapTuning t;
    float    fs;            // samples per second
    float    base[3];
    float    bg;
    float    m;             // the last sample's jolt size, g (tuning)
    float    jerk_now;      // the last sample-to-sample change, g (tuning)
    bool     picking;       // a deliberate second knock can be lighter
    bool     primed;
    uint8_t  state;         // 0 idle, 1 in a jolt, 2 waiting out its tail
    uint32_t n;             // samples seen
    uint32_t start;         // the jolt's first sample
    uint32_t settled;       // when it fell back
    uint32_t dead_left;     // samples before a new jolt may start
    uint32_t hold_left;     // samples before a tap may count (after a rejection)
    bool     after_tap;     // the dead time is a tap's
    uint8_t  below;         // samples in a row under half the threshold
    float    peak;
    float    bg_at_start;
    float    thr;
    float    before[3];     // the baseline when it began
    float    last[3];       // the previous sample
    float    jerk;          // the jolt's biggest sample-to-sample change
};

void tap_sensitivity(TapDetector* d, uint8_t level);
void tap_init(TapDetector* d, float sample_hz, TapTuning t);
// One sample, in g. Returns true when a tap is counted (at the end of its
// quiet tail). `ev`, when given, is filled whenever a jolt is decided.
bool tap_feed(TapDetector* d, float ax, float ay, float az, TapJolt* ev);
