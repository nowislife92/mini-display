#include <initializer_list>
#include <unity.h>
#include "notice.h"
void setUp() {}
void tearDown() {}

static void delayed_question_never_precedes_its_chat() {
    BoardNotice n;
    n.defer("Question for you", 77);
    for (uint32_t i = 77; i < 2077; ++i) {
        TEST_ASSERT_FALSE(n.tick(i));
        TEST_ASSERT_FALSE(n.shown());
    }
    n.clear(); // wc, clear, or disconnect
    TEST_ASSERT_FALSE(n.tick(3000));
    TEST_ASSERT_FALSE(n.shown());
}

static void standalone_question_wraps_and_expires() {
    BoardNotice n;
    n.defer("Permission needed!", UINT32_MAX - 500);
    TEST_ASSERT_TRUE(n.tick(1499));
    TEST_ASSERT_TRUE(n.shown());
    TEST_ASSERT_EQUAL_STRING("Permission needed!", n.text);
    TEST_ASSERT_TRUE(n.tick(119499));
    TEST_ASSERT_FALSE(n.shown());
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(delayed_question_never_precedes_its_chat);
    RUN_TEST(standalone_question_wraps_and_expires);
    return UNITY_END();
}
