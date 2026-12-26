#include "ding.h"
#include <math.h>

static const float TWO_PI_F = 6.28318530718f;

// Tone: C#5 plus faint 3rd, 2nd and 5th partials.
static const float F0 = 554.5f;
static const float P3 = 0.02f, P2 = 0.012f, P5 = 0.012f;
// Envelope: attack, then a slow ring and a fast strike decay.
static const float ATTACK_S = 0.0007f;
static const float SLOW = 0.55f, SLOW_TAU = 0.24f;
static const float FAST = 0.34f, FAST_TAU = 0.009f;
// Click: high-passed noise, gone in a few milliseconds.
static const float CLICK = 0.08f, CLICK_TAU = 0.0015f, CLICK_LEN_S = 0.02f;
// Overall level: +0.8 dB.
static const float LEVEL = 1.0964782f;

// Unit-variance uniform noise for frame `n`, from a counter hash (fixed seed),
// so any frame can be computed on its own and every build makes the same click.
static float noise(uint32_t n) {
    uint32_t h = n * 0x9E3779B9u + 7u;
    h ^= h >> 16; h *= 0x85EBCA6Bu;
    h ^= h >> 13; h *= 0xC2B2AE35u;
    h ^= h >> 16;
    const float u = (float)(h >> 8) * (1.0f / 16777216.0f);   // 0..1
    return (u * 2.0f - 1.0f) * 1.7320508f;
}

uint32_t ding_frames(uint32_t rate) {
    return (uint32_t)(DING_LENGTH_S * (float)rate);
}

float ding_value(uint32_t n, uint32_t rate) {
    if (rate == 0 || n >= ding_frames(rate)) return 0.0f;
    const float t = (float)n / (float)rate;
    const float ph = TWO_PI_F * F0 * t;
    const float tone = sinf(ph) + P3 * sinf(3.0f * ph) + P2 * sinf(2.0f * ph) + P5 * sinf(5.0f * ph);
    float atk = t / ATTACK_S;
    if (atk > 1.0f) atk = 1.0f;
    float y = atk * (SLOW * expf(-t / SLOW_TAU) + FAST * expf(-t / FAST_TAU)) * tone;
    if (t < CLICK_LEN_S) {
        // White noise minus its centred 4-frame mean: a crude high-pass.
        const float mean = (noise(n - 2) + noise(n - 1) + noise(n) + noise(n + 1)) * 0.25f;
        y += CLICK * expf(-t / CLICK_TAU) * (noise(n) - mean);
    }
    y *= LEVEL;
    if (y > 1.0f) y = 1.0f;
    if (y < -1.0f) y = -1.0f;
    return y;
}

int16_t ding_sample(uint32_t n, uint32_t rate, float gain) {
    return ding_sample_style(n, rate, gain, DING_STRIKE);
}

// DING_SOFT: see ding.h.
static const float SOFT_ATTACK_S = 0.015f;
static const float SOFT_TAU      = 0.32f;
static const float SOFT_FADE_S   = 0.25f;
static const float SOFT_LEVEL    = 0.93f;   // peak about -0.7 dBFS, like the strike

static float ding_value_soft(uint32_t n, uint32_t rate) {
    if (rate == 0 || n >= ding_frames(rate)) return 0.0f;
    const float t = (float)n / (float)rate;
    const float ph = TWO_PI_F * F0 * t;
    const float tone = sinf(ph) + P3 * sinf(3.0f * ph) + P2 * sinf(2.0f * ph);
    float env = expf(-t / SOFT_TAU);
    if (t < SOFT_ATTACK_S) env *= 0.5f - 0.5f * cosf(TWO_PI_F * 0.5f * t / SOFT_ATTACK_S);
    const float left = DING_LENGTH_S - t;
    if (left < SOFT_FADE_S) env *= 0.5f - 0.5f * cosf(TWO_PI_F * 0.5f * left / SOFT_FADE_S);
    float y = SOFT_LEVEL * env * tone;
    if (y > 1.0f) y = 1.0f;
    if (y < -1.0f) y = -1.0f;
    return y;
}

// Shifted notes use the board clock. Suppress any partial at or above Nyquist.
static float pitched(float t, float hz, float attack, float ring, float fast, float p2, float p3, float side,
                     float mix, uint32_t rate) {
    if (t < 0 || hz >= rate * 0.5f) return 0;
    const float ph = TWO_PI_F * hz * t;
    float y = sinf(ph);
    if (p2 && hz * 2 < rate * 0.5f) y += p2 * sinf(ph * 2);
    if (p3 && hz * 3 < rate * 0.5f) y += p3 * sinf(ph * 3);
    if (mix && hz * side < rate * 0.5f) y += mix * sinf(ph * side);
    float env = expf(-t / ring);
    if (fast > 0) env = 0.6f * env + 0.4f * expf(-t / fast);
    return y * env * fminf(1, t / attack) * fminf(1, (DING_LENGTH_S - t) / 0.02f);
}

float ding_value_style(uint32_t n, uint32_t rate, DingStyle style) {
    if (!rate || n >= ding_frames(rate)) return 0;
    const float t = (float)n / (float)rate;
    switch (style) {
    case 2:
        return 0.7f * pitched(t - 0.0f, 659.3f, 0.008f, 0.22f, 0.0f, 0.05f, 0.0f, 0.0f, 0.0f, rate) +
               0.7f * pitched(t - 0.13f, 987.8f, 0.008f, 0.22f, 0.0f, 0.05f, 0.0f, 0.0f, 0.0f, rate);
    case 3:
        return 0.78f * pitched(t, 784.0f, 0.008f, 0.07f, 0.0f, 0.05f, 0.0f, 0.0f, 0.0f, rate) +
               0.78f * pitched(t - 0.18f, 659.3f, 0.008f, 0.07f, 0.0f, 0.05f, 0.0f, 0.0f, 0.0f, rate) +
               0.82f * pitched(t - 0.36f, 523.25f, 0.008f, 0.26f, 0.0f, 0.05f, 0.0f, 0.0f, 0.0f, rate);
    case 4:
        return 0.86f * pitched(t - 0.0f, 784.0f, 0.002f, 0.09f, 0.012f, 0.25f, 0.08f, 0.0f, 0.0f, rate);
    case 5:
        return 0.78f * pitched(t - 0.0f, 1760.0f, 0.003f, 0.55f, 0.0f, 0.0f, 0.0f, 2.76f, 0.18f, rate) +
               0.039f * pitched(t - 0.0f, 9504.0f, 0.003f, 0.55f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate);
    case 6:
        return 0.91f * pitched(t - 0.0f, 1046.5f, 0.002f, 0.05f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate) +
               0.91f * pitched(t - 0.14f, 1046.5f, 0.002f, 0.05f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate);
    case 7:
        return 0.8f * pitched(t - 0.0f, 440.0f, 0.001f, 0.06f, 0.008f, 0.29f, 0.12f, 4.2f, 0.08f, rate);
    case 8:
        return 0.39f * pitched(t - 0.0f, 523.25f, 0.01f, 0.35f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate) +
               0.39f * pitched(t - 0.06f, 659.3f, 0.01f, 0.35f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate) +
               0.39f * pitched(t - 0.12f, 784.0f, 0.01f, 0.35f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, rate);
    case 9:
        return 0.76f * pitched(t - 0.0f, 1318.5f, 0.005f, 1.0f / 6.0f, 0.0f, 0.35f, 0.0f, 0.0f, 0.0f, rate);
    default:
        return style == DING_SOFT ? ding_value_soft(n, rate) : ding_value(n, rate);
    }
}

int16_t ding_sample_style(uint32_t n, uint32_t rate, float gain, DingStyle style) {
    if (gain < 0.0f) gain = 0.0f;
    if (gain > 1.0f) gain = 1.0f;
    return (int16_t)lrintf(ding_value_style(n, rate, style) * gain * 32767.0f);
}
