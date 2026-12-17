// Taps on the casing, from synthetic accelerometer samples at 448 Hz.
//   pio test -d firmware -e native -f test_tap_detect
#include <initializer_list>
#include <unity.h>
#include <math.h>
#include <stdio.h>
#include "tap_detect.h"
#include "desk_picker.h"

static const float FS = 448.0f;
static const float PI_F = 3.14159265f;

void setUp(void) {}
void tearDown(void) {}

// A signal: gravity on z (the board stands still), plus extras per sample.
typedef float (*Extra)(int n, int axis);

static int count_taps(Extra extra, int samples, float gx = 0, float gy = 0, float gz = 1.0f) {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    int taps = 0;
    for (int n = 0; n < samples; n++) {
        const float x = gx + (extra ? extra(n, 0) : 0);
        const float y = gy + (extra ? extra(n, 1) : 0);
        const float z = gz + (extra ? extra(n, 2) : 0);
        if (tap_feed(&d, x, y, z, nullptr)) taps++;
    }
    return taps;
}

static int ms(float t) { return (int)(t * FS / 1000.0f); }

// A finger tap as the 2.16 measured it: a knock ringing at ~150 Hz and
// dying away over ~35 ms (the casing rings for a while).
static float knock(int n, int at, float g) {
    const int k = n - at;
    if (k < 0 || k > ms(80)) return 0;
    const float t = k / FS;
    return g * expf(-t / 0.012f) * cosf(2 * PI_F * 150.0f * t);
}

static float one_tap(int n, int axis) { return axis == 0 ? knock(n, ms(500), 3.0f) : 0; }

static int strikes(uint8_t sensitivity, float g) {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    tap_sensitivity(&d, sensitivity);
    int hits = 0;
    for (int n=0; n<ms(6000); ++n) {
        const float x = knock(n % ms(500), ms(250), g);
        if (tap_feed(&d, x, 0, 1, nullptr)) ++hits;
    }
    return hits;
}
static void test_knock_thresholds() {
    TEST_ASSERT_EQUAL(12, strikes(0, .72f));
    TEST_ASSERT_EQUAL(0, strikes(1, .72f));
    TEST_ASSERT_EQUAL(12, strikes(1, .96f));
    TEST_ASSERT_EQUAL(0, strikes(2, .96f));
    TEST_ASSERT_EQUAL(12, strikes(2, 1.4f));
    TEST_ASSERT_EQUAL(0, strikes(0, .45f));
    TEST_ASSERT_EQUAL(0, strikes(255, .72f));
}
static void test_one_tap_counts_once(void) {
    TEST_ASSERT_EQUAL(1, count_taps(one_tap, ms(1500)));
}

static void test_still_board_never_taps(void) {
    TEST_ASSERT_EQUAL(0, count_taps(nullptr, ms(3000)));
}

static float two_apart(int n, int axis) {
    return axis == 0 ? knock(n, ms(500), 3.0f) + knock(n, ms(1000), 2.0f) : 0;
}

static void test_two_taps_half_a_second_apart(void) {
    TEST_ASSERT_EQUAL(2, count_taps(two_apart, ms(2000)));
}

static float two_close(int n, int axis) {
    return axis == 1 ? knock(n, ms(500), 3.0f) + knock(n, ms(600), 3.0f) : 0;
}

static void test_a_bounce_within_the_dead_time_is_one(void) {
    TEST_ASSERT_LESS_OR_EQUAL(1, count_taps(two_close, ms(2000)));
}

static float soft(int n, int axis) { return axis == 2 ? knock(n, ms(500), 0.5f) : 0; }

static void test_a_brush_too_light_is_nothing(void) {
    TEST_ASSERT_EQUAL(0, count_taps(soft, ms(1500)));
}

// A speaker under the board: steady 60 Hz at 0.3 g.
static float speaker(int n, int axis) {
    return axis == 2 ? 0.3f * sinf(2 * PI_F * 60.0f * n / FS) : 0;
}

static void test_a_playing_speaker_is_not_tapping(void) {
    TEST_ASSERT_EQUAL(0, count_taps(speaker, ms(4000)));
}

static float speaker_and_tap(int n, int axis) {
    return speaker(n, axis) + (axis == 0 ? knock(n, ms(2000), 3.0f) : 0);
}

static void test_no_taps_while_the_speaker_is_loud(void) {
    TEST_ASSERT_EQUAL(0, count_taps(speaker_and_tap, ms(4000)));
}

// Kick drums: 120 ms bursts of 55 Hz at 0.6 g, twice a second.
static float kicks(int n, int axis) {
    if (axis != 2) return 0;
    const int k = n % ms(500);
    if (k > ms(120)) return 0;
    const float t = k / FS;
    return 0.6f * expf(-t / 0.06f) * sinf(2 * PI_F * 55.0f * t);
}

static void test_kick_drums_are_not_taps(void) {
    TEST_ASSERT_EQUAL(0, count_taps(kicks, ms(5000)));
}

// A faint hum (0.02 g) doesn't hide a real tap.
static float hum_and_tap(int n, int axis) {
    return (axis == 2 ? 0.02f * sinf(2 * PI_F * 60.0f * n / FS) : 0) + (axis == 0 ? knock(n, ms(1500), 3.0f) : 0);
}

static void test_a_tap_over_a_faint_hum(void) {
    TEST_ASSERT_EQUAL(1, count_taps(hum_and_tap, ms(3000)));
}

// Turned by hand: gravity swings from z to x over half a second.
static float turned(int n, int axis) {
    const float t = fminf(fmaxf((n - ms(500)) / (float)ms(500), 0.0f), 1.0f);
    const float a = t * PI_F / 2;
    if (axis == 0) return sinf(a);
    if (axis == 2) return cosf(a) - 1.0f;
    return 0;
}

static void test_turning_the_board_is_not_a_tap(void) {
    TEST_ASSERT_EQUAL(0, count_taps(turned, ms(2000)));
}

// Picked up: 0.6 g for 300 ms.
static float lifted(int n, int axis) {
    return (axis == 2 && n > ms(500) && n < ms(800)) ? 0.6f : 0;
}

static void test_lifting_the_board_is_not_a_tap(void) {
    TEST_ASSERT_EQUAL(0, count_taps(lifted, ms(2000)));
}

static void test_the_event_says_why(void) {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    TapJolt ev = {};
    bool saw = false;
    for (int n = 0; n < ms(1500); n++) {
        if (tap_feed(&d, one_tap(n, 0), 0, 1.0f, &ev)) saw = true;
    }
    TEST_ASSERT_TRUE(saw);
    TEST_ASSERT_TRUE(ev.tap);
    TEST_ASSERT_EQUAL_STRING("tap", ev.why);
    TEST_ASSERT_TRUE(ev.peak_g > 2.0f);
    TEST_ASSERT_TRUE(ev.width_ms <= tap_tuning_default().max_width_ms);
}

// Three quick taps through the picker, from Here: Away, whatever the pace
// between 250 and 500 ms.
static DeskWord three_taps(int gap_ms) {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    DeskPicker p;
    desk_pick_cancel(&p);
    DeskWord sent = DESK_NONE;
    const int first = ms(500);
    for (int n = 0; n < ms(2500 + DESK_PICK_MS); n++) {
        float x = 0;
        for (int k = 0; k < 3; k++) x += knock(n, first + k * ms((float)gap_ms), 2.5f);
        const uint32_t now = (uint32_t)(n * 1000.0f / FS);
        if (tap_feed(&d, x, 0, 1.0f, nullptr)) desk_pick_tap(&p, DESK_HERE, now);
        const DeskWord w = desk_pick_tick(&p, DESK_HERE, now);
        if (w != DESK_NONE) sent = w;
    }
    return sent;
}

static void test_three_quick_taps_pick_away(void) {
    TEST_ASSERT_EQUAL(DESK_AWAY, three_taps(250));
    TEST_ASSERT_EQUAL(DESK_AWAY, three_taps(300));
    TEST_ASSERT_EQUAL(DESK_AWAY, three_taps(330));
    TEST_ASSERT_EQUAL(DESK_AWAY, three_taps(500));
}

// Short bass notes through a speaker under the board: 55 Hz cosine bursts,
// 0.5 g, decaying in `tau_ms`, every 500 ms.
static int bass_tau_ms = 35;
static float bass(int n, int axis) {
    if (axis != 2) return 0;
    const int k = n % ms(500);
    if (n < ms(500) || k > ms(150)) return 0;
    const float t = k / FS;
    return 0.5f * expf(-t / (bass_tau_ms / 1000.0f)) * cosf(2 * PI_F * 55.0f * t);
}

static void test_short_bass_notes_are_not_taps(void) {
    const int taus[] = {10, 15, 20, 30, 40};
    for (int tau : taus) {
        bass_tau_ms = tau;
        char why[48];
        snprintf(why, sizeof(why), "bass notes decaying in %d ms counted as taps", tau);
        TEST_ASSERT_EQUAL_MESSAGE(0, count_taps(bass, ms(4000)), why);
    }
}

// A tap with the board on its side (gravity on x).
static float side_tap(int n, int axis) { return axis == 1 ? knock(n, ms(500), 2.0f) : 0; }

static void test_a_tap_on_its_side(void) {
    TEST_ASSERT_EQUAL(1, count_taps(side_tap, ms(1500), 1.0f, 0, 0));
}

// The sample counter wraps after 111 days at 448 Hz: taps still count.
static void test_the_sample_counter_wraps(void) {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    d.n = 0xFFFFFFFFu - (uint32_t)ms(200);
    int taps = 0;
    for (int n = 0; n < ms(2000); n++)
        if (tap_feed(&d, two_apart(n, 0), 0, 1.0f, nullptr)) taps++;
    TEST_ASSERT_EQUAL(2, taps);
}

// A run of strong, quick knocks (4 g, a quarter second apart): every one
// counts, none raises the background.
static float knocks(int n, int axis) {
    if (axis != 0) return 0;
    float x = 0;
    for (int k = 0; k < 6; k++) x += knock(n, ms(500) + k * ms(250), 4.0f);
    return x;
}

static void test_a_run_of_strong_knocks_all_count(void) {
    TEST_ASSERT_EQUAL(6, count_taps(knocks, ms(3000)));
}

// After opening, softer strikes should still count at both requested speeds.
// These waveforms approximate casing ring-down, not captured samples.
static void test_normal_repeats() {
    for (int gap : {500,1000}) {
        TapDetector d;
        tap_init(&d, FS, tap_tuning_default());
        int steps = 0;
        for (int n = 0; n < ms(500+10*gap); n++) {
            float x=0;
            for (int k=0;k<10;k++) x += knock(n, ms(500+k*gap), k ? .61f : 1.1f);
            d.picking = steps > 0;
            if (tap_feed(&d, x,0,1,nullptr)) ++steps;
        }
        printf("gap %d ms: %d steps, bg %.4f g\\n",gap,steps,d.bg);
        TEST_ASSERT_EQUAL(10,steps);
    }
}

static void test_picker_rejects_small_vibrations_and_low_frequency_bumps() {
    TapDetector d;
    tap_init(&d, FS, tap_tuning_default());
    d.picking = true;
    int steps=0;
    for (int n=0;n<ms(5000);n++) {
        float x = knock(n, ms(500), .23f) + knock(n,ms(1100),.36f);
        if (tap_feed(&d,x,0,1 + 1.5f*bass(n,2),nullptr)) steps++;
    }
    TEST_ASSERT_EQUAL(0, steps);
}
static void test_touch_moves_without_sending_until_timeout() {
    DeskPicker p{};
    TEST_ASSERT_FALSE(desk_pick_touch(&p,150,136,0));
    desk_pick_tap(&p,DESK_HERE,0);
    TEST_ASSERT_FALSE(desk_pick_touch(&p,150,360,80));
    TEST_ASSERT_TRUE(desk_pick_touch(&p,150,206,200));
    TEST_ASSERT_EQUAL(DESK_PHONE,p.shown);
    TEST_ASSERT_TRUE(desk_pick_touch(&p,150,280,2000));
    TEST_ASSERT_EQUAL(DESK_NONE,desk_pick_tick(&p,DESK_HERE,1999 + DESK_PICK_MS));
    TEST_ASSERT_EQUAL(DESK_AWAY,desk_pick_tick(&p,DESK_HERE,2000 + DESK_PICK_MS));
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_touch_moves_without_sending_until_timeout);
    RUN_TEST(test_picker_rejects_small_vibrations_and_low_frequency_bumps);
    RUN_TEST(test_normal_repeats);
    RUN_TEST(test_knock_thresholds);
    RUN_TEST(test_one_tap_counts_once);
    RUN_TEST(test_still_board_never_taps);
    RUN_TEST(test_two_taps_half_a_second_apart);
    RUN_TEST(test_a_bounce_within_the_dead_time_is_one);
    RUN_TEST(test_a_brush_too_light_is_nothing);
    RUN_TEST(test_a_playing_speaker_is_not_tapping);
    RUN_TEST(test_no_taps_while_the_speaker_is_loud);
    RUN_TEST(test_kick_drums_are_not_taps);
    RUN_TEST(test_a_tap_over_a_faint_hum);
    RUN_TEST(test_turning_the_board_is_not_a_tap);
    RUN_TEST(test_lifting_the_board_is_not_a_tap);
    RUN_TEST(test_the_event_says_why);
    RUN_TEST(test_three_quick_taps_pick_away);
    RUN_TEST(test_short_bass_notes_are_not_taps);
    RUN_TEST(test_a_tap_on_its_side);
    RUN_TEST(test_the_sample_counter_wraps);
    RUN_TEST(test_a_run_of_strong_knocks_all_count);
    return UNITY_END();
}
