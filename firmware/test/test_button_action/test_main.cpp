#include <unity.h>
#include "button_action.h"
void setUp() {}
void tearDown() {}

static void test_live_actions() {
    TEST_ASSERT_EQUAL(6, BTN_ACT_BRIGHTNESS);
    TEST_ASSERT_EQUAL(7, BTN_ACT_NEXT_ACCOUNT);
    TEST_ASSERT_EQUAL(8, BTN_ACT_DESK_CYCLE);
    TEST_ASSERT_EQUAL(9, BTN_ACT_HIDE_OR_NIGHT);
    for (int i = 6; i <= 9; ++i) TEST_ASSERT_EQUAL(i, button_action_clamp(i, -1));
}
static void test_retired_shortcuts_are_inert() {
    const int legacy[] = {0, 1, 2, 3, 4, 5, 0x10310, 0x1112c, 0x200cd};
    for (int i : legacy) TEST_ASSERT_EQUAL(0, button_action_clamp(i, BTN_ACT_BRIGHTNESS));
}
static void test_invalid_packets_preserve_preferences() {
    const int invalid[] = {-1, 10, 100, 0x10000, 0x20000, 0x20400, 0x7fffffff};
    for (int i : invalid) TEST_ASSERT_EQUAL(-1, button_action_clamp(i, -1));
}
int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_live_actions);
    RUN_TEST(test_retired_shortcuts_are_inert);
    RUN_TEST(test_invalid_packets_preserve_preferences);
    return UNITY_END();
}
