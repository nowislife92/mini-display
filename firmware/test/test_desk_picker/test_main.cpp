// The Desk Status picker that casing taps open.
//   pio test -d firmware -e native -f test_desk_picker
#include <unity.h>
#include "desk_picker.h"

void setUp(void) {}
void tearDown(void) {}

static DeskPicker fresh(void) {
    DeskPicker p;
    desk_pick_cancel(&p);
    return p;
}

static void test_a_lone_tap_shows_and_sends_nothing(void) {
    DeskPicker p = fresh();
    TEST_ASSERT_EQUAL(PickTap::OPENED, desk_pick_tap(&p, DESK_PHONE, 1000));
    TEST_ASSERT_EQUAL(DESK_PHONE, p.shown);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_PHONE, 5999));
    TEST_ASSERT_TRUE(p.open);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_PHONE, 6000));
    TEST_ASSERT_FALSE(p.open);
}

static void test_taps_cycle_and_only_the_final_choice_is_sent(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0);
    TEST_ASSERT_EQUAL(PickTap::MOVED, desk_pick_tap(&p, DESK_HERE, 400));
    TEST_ASSERT_EQUAL(DESK_PHONE, p.shown);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 1000));   // nothing in between
    desk_pick_tap(&p, DESK_HERE, 800);
    TEST_ASSERT_EQUAL(DESK_AWAY, p.shown);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 5799));
    TEST_ASSERT_EQUAL(DESK_AWAY, desk_pick_tick(&p, DESK_HERE, 5800));
    TEST_ASSERT_FALSE(p.open);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 9000));    // once
}

static void test_away_wraps_to_here(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_AWAY, 0);
    desk_pick_tap(&p, DESK_AWAY, 300);
    TEST_ASSERT_EQUAL(DESK_HERE, p.shown);
}

static void test_a_full_loop_sends_nothing(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_PHONE, 0);
    for (int i = 1; i <= 3; i++) desk_pick_tap(&p, DESK_PHONE, i * 300);
    TEST_ASSERT_EQUAL(DESK_PHONE, p.shown);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_PHONE, 900 + DESK_PICK_MS));
    TEST_ASSERT_FALSE(p.open);
}

static void test_every_tap_restarts_the_countdown(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0);
    desk_pick_tap(&p, DESK_HERE, 2500);
    TEST_ASSERT_EQUAL(DESK_PICK_MS, desk_pick_left(&p, 2500));
    desk_pick_tap(&p, DESK_HERE, 5000);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 9000));
    TEST_ASSERT_TRUE(p.open);
    TEST_ASSERT_EQUAL(1000, desk_pick_left(&p, 9000));
    TEST_ASSERT_EQUAL(DESK_AWAY, p.shown);          // here → phone → away
    TEST_ASSERT_EQUAL(DESK_AWAY, desk_pick_tick(&p, DESK_HERE, 10000));
    TEST_ASSERT_FALSE(p.open);
}

static void test_no_status_no_picker(void) {
    DeskPicker p = fresh();
    TEST_ASSERT_EQUAL(PickTap::REFUSED, desk_pick_tap(&p, DESK_NONE, 0));
    TEST_ASSERT_FALSE(p.open);
    TEST_ASSERT_EQUAL(0, desk_pick_left(&p, 0));
}

static void test_status_gone_mid_pick_closes_without_sending(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0);
    desk_pick_tap(&p, DESK_HERE, 300);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_NONE, 500));
    TEST_ASSERT_FALSE(p.open);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 5000));
}

static void test_link_drop_cancels(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0);
    desk_pick_tap(&p, DESK_HERE, 300);
    desk_pick_cancel(&p);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 5000));
}

static void test_a_choice_someone_else_already_made_is_not_sent(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0);
    desk_pick_tap(&p, DESK_HERE, 300);                 // phone
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_PHONE, 5300));   // the app set phone meanwhile
}

static void test_words_round_trip(void) {
    TEST_ASSERT_EQUAL(DESK_AWAY, desk_word_parse("away"));
    TEST_ASSERT_EQUAL(DESK_NONE, desk_word_parse(""));
    TEST_ASSERT_EQUAL(DESK_NONE, desk_word_parse("cycle"));
    TEST_ASSERT_EQUAL(DESK_NONE, desk_word_parse(nullptr));
    TEST_ASSERT_EQUAL_STRING("phone", desk_word_name(DESK_PHONE));
    TEST_ASSERT_EQUAL_STRING("", desk_word_name(DESK_NONE));
}

static void test_millis_wrap(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 0xFFFFFF00u);
    desk_pick_tap(&p, DESK_HERE, 0xFFFFFF80u);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 0x00000100u));
    TEST_ASSERT_EQUAL(DESK_PHONE, desk_pick_tick(&p, DESK_HERE, (uint32_t)(0xFFFFFF80u + (uint32_t)DESK_PICK_MS)));
}

static void test_five_seconds_from_last_touch(void) {
    DeskPicker p = fresh();
    desk_pick_tap(&p, DESK_HERE, 100);
    TEST_ASSERT_TRUE(desk_pick_touch(&p, 190, 195, 4800));
    TEST_ASSERT_EQUAL(5000, desk_pick_left(&p, 4800));
    int last = 400;
    for (unsigned i = 0; i < 5000; ++i) {
        const int px = desk_bar_pixels(desk_pick_left(&p, 4800 + i));
        TEST_ASSERT_TRUE(px > 0 && px <= last && last - px <= 1);
        last = px;
    }
    TEST_ASSERT_EQUAL(0, desk_bar_pixels(desk_pick_left(&p, 9800)));
    TEST_ASSERT_EQUAL(DESK_PHONE, desk_pick_tick(&p, DESK_HERE, 9800));
    TEST_ASSERT_FALSE(p.open);
    TEST_ASSERT_EQUAL(DESK_NONE, desk_pick_tick(&p, DESK_HERE, 9801));
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_a_lone_tap_shows_and_sends_nothing);
    RUN_TEST(test_taps_cycle_and_only_the_final_choice_is_sent);
    RUN_TEST(test_away_wraps_to_here);
    RUN_TEST(test_a_full_loop_sends_nothing);
    RUN_TEST(test_every_tap_restarts_the_countdown);
    RUN_TEST(test_no_status_no_picker);
    RUN_TEST(test_status_gone_mid_pick_closes_without_sending);
    RUN_TEST(test_link_drop_cancels);
    RUN_TEST(test_a_choice_someone_else_already_made_is_not_sent);
    RUN_TEST(test_words_round_trip);
    RUN_TEST(test_five_seconds_from_last_touch);
    RUN_TEST(test_millis_wrap);
    return UNITY_END();
}
