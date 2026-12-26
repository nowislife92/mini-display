#pragma once
#include <stdint.h>

// The default sound (attention alert and session-reset chime):
// a ding at C#5. A sine strike with three faint partials, a 0.7 ms attack,
// a two-stage decay (a fast 9 ms fall into a slow 0.24 s ring) and a short
// high-passed noise click at the start, synthesized here so no audio file
// ships. The desktop app plays the same ding (mini-display-app/src/chime.rs);
// keep the two in step.
//
// Pure math, no Arduino: native-tested in test/test_ding.

#define DING_LENGTH_S   1.67f     // the ring is ~-65 dB by then

// Frames in one ding at `rate` Hz.
uint32_t ding_frames(uint32_t rate);

// Frame `n` of the ding at `rate` Hz, in -1..1 (0 past the end). Peaks at
// about -0.6 dBFS.
float ding_value(uint32_t n, uint32_t rate);

// Frame `n` as a 16-bit sample at `gain` (0..1 of the ding's own level).
int16_t ding_sample(uint32_t n, uint32_t rate, float gain);

// A softer envelope of the same C#5, for boards whose small speaker turns the
// strike and click into a crack: a 15 ms raised-cosine attack, no strike, no
// click, the 2nd and 3rd partials only, one 0.32 s ring and a 0.25 s
// raised-cosine fade to silence at the end. Same length, about the same peak.
// Firmware only (the desktop plays DING_STRIKE); a board picks it in its
// ChimeConfig.
enum DingStyle {
    DING_STRIKE = 0,
    DING_SOFT = 1,
    DING_RISE,
    DING_FALL,
    DING_PLUCK,
    DING_GLASS,
    DING_DOUBLE,
    DING_KNOCK,
    DING_CHORD,
    DING_BELL,
    DING_LAST = DING_BELL
};

float   ding_value_style(uint32_t n, uint32_t rate, DingStyle style);
int16_t ding_sample_style(uint32_t n, uint32_t rate, float gain, DingStyle style);

// Wire 0 is silent, 1 selects the original strike, and 2..9 are pitched envelopes.
inline bool ding_pick_valid(unsigned pick) { return pick <= DING_LAST; }
inline DingStyle ding_style(uint8_t pick) {
    return pick >= 2 && ding_pick_valid(pick) ? (DingStyle)pick : DING_STRIKE;
}

// Share of the common level a board renders. The codec adds about 10 dB at
// full volume. The other sounds were tuned by ear with their peaks clipped;
// on Bell's pure high note that is heard as distortion.
inline float ding_headroom(DingStyle style) { return style == DING_BELL ? 0.263f : 1.0f; }

// Chat, back, warning, limit, question and weather. Saved selections win.
static constexpr uint8_t DING_DEFAULTS[] = {1, 2, 3, 7, 6, 0};

// Steps through 40 keep the original integer arithmetic. Above 70 the
// sample is already at full strength, so only the codec level changes.
struct DingLevel {
    uint8_t percent;
    uint8_t codec;
};
inline DingLevel ding_level(uint8_t volume) {
    static constexpr DingLevel steps[] = {
        {0, 77}, {10, 77}, {20, 77}, {30, 77}, {40, 77}, {55, 77},
        {75, 77}, {100, 77}, {100, 79}, {100, 81}, {100, 83}
    };
    return steps[volume <= 100 && volume % 10 == 0 ? volume / 10 : 0];
}
inline bool ding_volume_valid(int value) { return value >= 0 && value <= 100 && value % 10 == 0; }
inline uint8_t& ding_volume() {
    static uint8_t value = 100;
    return value;
}
inline int16_t ding_scaled(int16_t sample, uint8_t volume) {
    return (int16_t)((int32_t)sample * ding_level(volume).percent / 100);
}
