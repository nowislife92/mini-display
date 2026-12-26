// ding: the synthesized chime (pitch, attack, strike, ring, click, level).
//   pio test -d firmware -e native -f test_ding
// The golden frames are shared with the desktop's chime.rs tests: the two
// must make the same sound.
#include <unity.h>
#include <math.h>
#include "chime_queue.h"

static const uint32_t RATE = 44100;

void setUp(void) {}
void tearDown(void) {}

static float peak(uint32_t a, uint32_t b) {
    float p = 0;
    for (uint32_t n = a; n < b; n++) p = fmaxf(p, fabsf(ding_value(n, RATE)));
    return p;
}

static void test_length(void) {
    TEST_ASSERT_EQUAL_UINT32(73647, ding_frames(RATE));
    TEST_ASSERT_EQUAL_FLOAT(0.0f, ding_value(ding_frames(RATE), RATE));
    TEST_ASSERT_EQUAL_FLOAT(0.0f, ding_value(0, 0));
    // The ring is down to about -65 dB at the cut.
    TEST_ASSERT_TRUE(peak(ding_frames(RATE) - 200, ding_frames(RATE)) < 0.001f);
}

static void test_strike_peaks_just_under_full_scale(void) {
    const float p = peak(0, RATE / 10);
    TEST_ASSERT_TRUE(p > 0.9f && p < 1.0f);   // about -0.4 dBFS
    // The attack is under a millisecond: near full strike by 1.5 ms.
    TEST_ASSERT_TRUE(peak(0, 10) < 0.2f);
    TEST_ASSERT_TRUE(peak(40, 80) > 0.9f);
}

static void test_two_stage_decay(void) {
    // The fast stage: 50 ms in, the level has dropped well below the strike.
    const uint32_t period = (uint32_t)(RATE / 554.5f) + 1;
    TEST_ASSERT_TRUE(peak(RATE / 20, RATE / 20 + period) < 0.6f * peak(40, 80));
    // The slow ring: one 0.24 s time constant later, 1/e of the level.
    const uint32_t t = RATE / 10, tau = (uint32_t)(0.24f * RATE);
    const float ratio = peak(t + tau, t + tau + period) / peak(t, t + period);
    TEST_ASSERT_FLOAT_WITHIN(0.03f, 1.0f / 2.71828f, ratio);
}

static void test_rings_at_c_sharp_5(void) {
    int rising = 0;
    for (uint32_t n = RATE / 50; n < RATE / 50 + RATE / 2; n++)
        if (ding_value(n - 1, RATE) < 0 && ding_value(n, RATE) >= 0) rising++;
    TEST_ASSERT_INT_WITHIN(2, 277, rising);
}

static void test_picks_stop_at_the_bell(void) {
    TEST_ASSERT_TRUE(ding_pick_valid(9));
    TEST_ASSERT_FALSE(ding_pick_valid(10));
    TEST_ASSERT_EQUAL(DING_BELL, ding_style(9));
    TEST_ASSERT_EQUAL(DING_STRIKE, ding_style(10));
}

static void test_bell_never_clips_at_full_volume(void) {
    // chime.cpp's DING_GAIN, then the ES8311's 0.5 dB steps around 191.
    const int reg = ding_level(100).codec * 256 / 100 - 1;
    const float codec = powf(10.0f, (reg - 191) * 0.5f / 20.0f);
    float p = 0;
    for (uint32_t n = 0; n < RATE / 10; n++) p = fmaxf(p, fabsf(ding_value_style(n, RATE, DING_BELL)));
    p *= 0.7f * ding_headroom(DING_BELL) * codec;
    TEST_ASSERT_TRUE(p > 0.4f && p < 0.6f);
}

static void test_golden_frames(void) {
    // Strike with the click, then the ring (matches the reference tone).
    const struct { uint32_t n; float v; } golden[] = {
        {20, 0.588196f}, {100, 0.892679f}, {441, -0.209996f},
        {1000, -0.269436f}, {4410, 0.131246f}, {10000, -0.231227f},
    };
    for (unsigned i = 0; i < sizeof golden / sizeof golden[0]; i++)
        TEST_ASSERT_FLOAT_WITHIN(2e-4f, golden[i].v, ding_value(golden[i].n, RATE));
}

static void test_samples_scale_and_clamp(void) {
    const uint32_t n = 100;
    TEST_ASSERT_EQUAL_INT16(0, ding_sample(n, RATE, 0.0f));
    const int16_t full = ding_sample(n, RATE, 1.0f);
    TEST_ASSERT_EQUAL_INT16(full, ding_sample(n, RATE, 2.0f));
    TEST_ASSERT_INT_WITHIN(1, full / 2, ding_sample(n, RATE, 0.5f));
}

static float peak_soft(uint32_t a, uint32_t b) {
    float p = 0;
    for (uint32_t n = a; n < b; n++) p = fmaxf(p, fabsf(ding_value_style(n, RATE, DING_SOFT)));
    return p;
}

static void test_soft_envelope(void) {
    // The strike style is the plain ding.
    TEST_ASSERT_EQUAL_FLOAT(ding_value(100, RATE), ding_value_style(100, RATE, DING_STRIKE));
    // Fades in: near silent in the first millisecond, full by 20 ms.
    TEST_ASSERT_TRUE(peak_soft(0, RATE / 1000) < 0.02f);
    const float p = peak_soft(0, RATE / 10);
    TEST_ASSERT_TRUE(p > 0.85f && p < 1.0f);
    TEST_ASSERT_TRUE(peak_soft(RATE / 50, RATE / 50 + 100) > 0.85f);
    // No click: no sample-to-sample jump bigger than the tone's own slope.
    float jump = 0;
    for (uint32_t n = 1; n < RATE / 10; n++)
        jump = fmaxf(jump, fabsf(ding_value_style(n, RATE, DING_SOFT) - ding_value_style(n - 1, RATE, DING_SOFT)));
    TEST_ASSERT_TRUE(jump < 0.1f);
    // Fades out to silence by the end, same length as the strike.
    TEST_ASSERT_TRUE(peak_soft(ding_frames(RATE) - 200, ding_frames(RATE)) < 0.0005f);
    TEST_ASSERT_EQUAL_FLOAT(0.0f, ding_value_style(ding_frames(RATE), RATE, DING_SOFT));
    // Same note.
    int rising = 0;
    for (uint32_t n = RATE / 50; n < RATE / 50 + RATE / 2; n++)
        if (ding_value_style(n - 1, RATE, DING_SOFT) < 0 && ding_value_style(n, RATE, DING_SOFT) >= 0) rising++;
    TEST_ASSERT_INT_WITHIN(2, 277, rising);
}

static void test_shared_sound_frames() {
    const int frames[][3] = {
#include "frames.inc"
    };
    for (auto& row : frames)
        TEST_ASSERT_INT_WITHIN(3, row[2], ding_sample_style(row[1], 11025, 1, ding_style(row[0])));
}

static void test_volume() {
    TEST_ASSERT_EQUAL(100, ding_volume());
    for (int i = -10; i <= 110; ++i)
        TEST_ASSERT_EQUAL(i >= 0 && i <= 100 && i % 10 == 0, ding_volume_valid(i));
    const int samples[] = {-32768, -9, 0, 11, 32767};
    const unsigned levels[] = {0, 10, 20, 30, 40, 55, 75, 100, 100, 100, 100};
    const unsigned codecs[] = {77, 77, 77, 77, 77, 77, 77, 77, 79, 81, 83};
    for (int i = 0; i <= 10; ++i) {
        TEST_ASSERT_EQUAL(codecs[i], ding_level(i * 10).codec);
        for (int s : samples)
            TEST_ASSERT_EQUAL(s * (int)levels[i] / 100, ding_scaled(s, i * 10));
    }
    const uint8_t defaults[] = {1, 2, 3, 7, 6, 0};
    TEST_ASSERT_EQUAL_UINT8_ARRAY(defaults, DING_DEFAULTS, 6);
    for (int i = 0; i < 6; i++)
        for (int j = 0; j < i; j++)
            TEST_ASSERT_TRUE(!DING_DEFAULTS[i] || DING_DEFAULTS[i] != DING_DEFAULTS[j]);
}

static void test_silent_boot_and_first_real_alert() {
    ChimeQueue q;
    ChimeRequest out{};
    // A cold start applies even the loudest saved level without requesting audio.
    TEST_ASSERT_EQUAL(83, q.prepare_codec(true, false, 100, 77));
    TEST_ASSERT_FALSE(q.waiting());
    q.finish(DING_STRIKE, true);
    TEST_ASSERT_FALSE(q.dispatch(true, 83));
    TEST_ASSERT_FALSE(q.begin(out));
    // The first event can arrive before its own samples are ready.
    TEST_ASSERT_TRUE(q.submit({DING_RISE, 100, 1, 1000, false}));
    TEST_ASSERT_EQUAL(DING_RISE, q.next_clip(false));
    TEST_ASSERT_FALSE(q.dispatch(true, 83));
    q.finish(DING_RISE, true);
    TEST_ASSERT_TRUE(q.dispatch(true, 83));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_EQUAL(DING_RISE, out.style);
    TEST_ASSERT_FALSE(out.preview);
    TEST_ASSERT_FALSE(q.dispatch(true, 83));
    TEST_ASSERT_FALSE(q.begin(out));
}

static void test_codec_updates_only_when_idle_and_before_preview() {
    ChimeQueue q;
    ChimeRequest out{};
    q.finish(DING_STRIKE, true);
    TEST_ASSERT_EQUAL(83, q.prepare_codec(false, false, 100, 77)); // quiet boot
    TEST_ASSERT_EQUAL(-1, q.prepare_codec(true, false, 100, 83));
    TEST_ASSERT_EQUAL(77, q.prepare_codec(true, false, 40, 83));
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 40, 1, 1, false}));
    TEST_ASSERT_TRUE(q.dispatch(true, 77));
    TEST_ASSERT_EQUAL(-1, q.prepare_codec(true, false, 90, 77)); // armed
    TEST_ASSERT_TRUE(q.begin(out));
    q.started_or_aborted();
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 90, 1, 2, true}));
    TEST_ASSERT_EQUAL(-1, q.prepare_codec(true, true, 90, 77));
    TEST_ASSERT_TRUE(q.stop_playback());
    TEST_ASSERT_FALSE(q.dispatch(true, 77));
    TEST_ASSERT_EQUAL(81, q.prepare_codec(true, false, 90, 77));
    TEST_ASSERT_TRUE(q.dispatch(true, 81));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_EQUAL(90, out.volume);
    TEST_ASSERT_EQUAL(81, out.codec());
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 0, 1, 3, true}));
    TEST_ASSERT_EQUAL(-1, q.prepare_codec(false, true, 0, 81));
    TEST_ASSERT_TRUE(q.stop_playback());
    TEST_ASSERT_FALSE(q.dispatch(true, 81));
    TEST_ASSERT_FALSE(q.begin(out));
}

static void test_codec_tuning_is_one_request() {
    ChimeQueue q;
    ChimeRequest out{};
    q.finish(DING_STRIKE, true);
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 40, 1.4f, 1, false, 87}));
    TEST_ASSERT_EQUAL(87, q.prepare_codec(true, false, 40, 77));
    TEST_ASSERT_TRUE(q.dispatch(true, 87));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_EQUAL(87, out.codec());
    TEST_ASSERT_EQUAL(-1, q.prepare_codec(true, true, 40, 87));
    TEST_ASSERT_EQUAL(77, q.prepare_codec(true, false, 40, 87));
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 40, 1, 2, false}));
    TEST_ASSERT_FALSE(q.dispatch(true, 87));
    TEST_ASSERT_TRUE(q.dispatch(true, 77));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_EQUAL(77, out.codec());
    TEST_ASSERT_EQUAL_FLOAT(1.0f, out.scale);
}

static void test_cold_preview_preempts_boot_render_and_waits_for_all_frames() {
    ChimeQueue q;
    ChimeRequest out{};
    TEST_ASSERT_EQUAL(DING_STRIKE, q.next_clip(false));
    TEST_ASSERT_TRUE(q.submit({DING_FALL, 50, 1, 27097, true}));
    TEST_ASSERT_FALSE(q.submit({DING_STRIKE, 100, 1, 27098, false}));
    TEST_ASSERT_EQUAL(DING_FALL, q.next_clip(false));
    TEST_ASSERT_FALSE(q.dispatch(true));
    q.finish(DING_STRIKE, true); // interrupted render just completed
    TEST_ASSERT_FALSE(q.dispatch(true));
    q.finish(DING_FALL, true);
    TEST_ASSERT_TRUE(q.dispatch(true));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_EQUAL(DING_FALL, out.style);
    TEST_ASSERT_EQUAL(27097, out.at);
    TEST_ASSERT_EQUAL(50, out.volume);
    TEST_ASSERT_FALSE(q.dispatch(true));
    TEST_ASSERT_EQUAL(DING_RISE, q.next_clip(false));
    TEST_ASSERT_TRUE(q.submit({DING_FALL, 90, 1, 30000, true}));
    TEST_ASSERT_TRUE(q.dispatch(true));
    TEST_ASSERT_TRUE(q.begin(out)); // warm, no render
    TEST_ASSERT_EQUAL(90, out.volume);
}

static void test_latest_preview_and_quiet_cancellation() {
    ChimeQueue q;
    ChimeRequest out{};
    q.submit({DING_STRIKE, 100, 1, 1, false});
    q.submit({DING_GLASS, 100, 1, 2, true});
    q.submit({DING_CHORD, 100, 1, 3, true});
    TEST_ASSERT_EQUAL(DING_CHORD, q.next_clip(false));
    q.finish(DING_GLASS, true);
    TEST_ASSERT_FALSE(q.dispatch(true));
    TEST_ASSERT_FALSE(q.dispatch(false));
    q.finish(DING_CHORD, true);
    TEST_ASSERT_FALSE(q.dispatch(true)); // no delayed preview after quiet hours
    q.submit({DING_FALL, 100, 1, 4, true});
    q.submit({DING_RISE, 0, 1, 5, true});
    TEST_ASSERT_FALSE(q.dispatch(true)); // immediate mute, even without samples
    TEST_ASSERT_TRUE(q.stop_playback());
    TEST_ASSERT_FALSE(q.begin(out));
    TEST_ASSERT_FALSE(q.waiting());
}

static void test_quiet_revokes_dispatched_and_active_previews() {
    ChimeQueue q;
    ChimeRequest out{};
    q.finish(DING_CHORD, true);
    const ChimeRequest r{DING_CHORD, 90, 1, 20000, true};
    q.submit(r);
    TEST_ASSERT_TRUE(q.dispatch(true));
    TEST_ASSERT_FALSE(q.submit({DING_STRIKE, 100, 1, 20100, false}));
    TEST_ASSERT_FALSE(q.dispatch(false)); // night starts before the worker wakes
    TEST_ASSERT_FALSE(q.begin(out));
    q.submit(r);
    TEST_ASSERT_TRUE(q.dispatch(true));
    TEST_ASSERT_TRUE(q.begin(out));
    TEST_ASSERT_FALSE(q.stop_playback());
    TEST_ASSERT_FALSE(q.submit({DING_STRIKE, 100, 1, 20102, false})); // amp warming
    q.started_or_aborted();
    TEST_ASSERT_TRUE(q.submit({DING_STRIKE, 100, 1, 20110, false}));
    TEST_ASSERT_FALSE(q.dispatch(false)); // night begins during a clip
    TEST_ASSERT_TRUE(q.stop_playback());
    TEST_ASSERT_FALSE(q.dispatch(true));  // leaving night cannot restart it
    TEST_ASSERT_TRUE(q.stop_playback());
    TEST_ASSERT_FALSE(q.begin(out));
}

static void test_failed_render_cannot_block_rest_of_cache() {
    ChimeQueue q;
    ChimeRequest r{DING_KNOCK, 100, 1, 1, true};
    q.submit(r);
    q.finish(DING_KNOCK, false);
    TEST_ASSERT_FALSE(q.waiting());
    TEST_ASSERT_FALSE(q.submit(r));
    TEST_ASSERT_FALSE(q.dispatch(true));
    for (int i = 0; i <= DING_LAST; ++i) {
        if (i == DING_KNOCK || i == DING_SOFT) continue;
        TEST_ASSERT_EQUAL(i, q.next_clip(false));
        q.finish((DingStyle)i, true);
    }
    TEST_ASSERT_EQUAL(-1, q.next_clip(false));
    TEST_ASSERT_EQUAL(DING_SOFT, q.next_clip(true));
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_silent_boot_and_first_real_alert);
    RUN_TEST(test_cold_preview_preempts_boot_render_and_waits_for_all_frames);
    RUN_TEST(test_latest_preview_and_quiet_cancellation);
    RUN_TEST(test_quiet_revokes_dispatched_and_active_previews);
    RUN_TEST(test_failed_render_cannot_block_rest_of_cache);
    RUN_TEST(test_volume);
    RUN_TEST(test_codec_updates_only_when_idle_and_before_preview);
    RUN_TEST(test_codec_tuning_is_one_request);
    RUN_TEST(test_shared_sound_frames);
    RUN_TEST(test_length);
    RUN_TEST(test_strike_peaks_just_under_full_scale);
    RUN_TEST(test_two_stage_decay);
    RUN_TEST(test_rings_at_c_sharp_5);
    RUN_TEST(test_picks_stop_at_the_bell);
    RUN_TEST(test_bell_never_clips_at_full_volume);
    RUN_TEST(test_golden_frames);
    RUN_TEST(test_samples_scale_and_clamp);
    RUN_TEST(test_soft_envelope);
    return UNITY_END();
}
