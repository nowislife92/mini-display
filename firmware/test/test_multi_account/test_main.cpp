// multi_account: parsing the app's list-only write and how long it lives.
//   pio test -d firmware -e native -f test_multi_account
#include <unity.h>
#include <string.h>
#include "multi_account.h"

void setUp(void) { account_list_clear(); }
void tearDown(void) {}

static const char* FOUR =
    "{\"ma\":[{\"n\":\"Personal\",\"w\":91,\"wr\":2580,\"wf\":74,\"u\":1},"
    "{\"n\":\"Work\",\"w\":89,\"wr\":6300,\"wf\":82,\"st\":1},"
    "{\"n\":\"Dev\"},"
    "{\"n\":\"Codex\",\"w\":0,\"wr\":10079,\"cx\":1}]}";

static void test_parses_three_claude_and_codex(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse(FOUR, &l));
    TEST_ASSERT_EQUAL_UINT8(4, l.n);
    TEST_ASSERT_EQUAL_STRING("Personal", l.e[0].label);
    TEST_ASSERT_EQUAL_INT16(91, l.e[0].weekly_pct);
    TEST_ASSERT_EQUAL_INT16(2580, l.e[0].weekly_reset_mins);
    TEST_ASSERT_EQUAL_INT16(74, l.e[0].fable_pct);
    TEST_ASSERT_TRUE(l.e[0].in_use);
    TEST_ASSERT_FALSE(l.e[0].codex);
    TEST_ASSERT_EQUAL_INT16(-1, l.e[0].session_pct);
    TEST_ASSERT_TRUE(l.e[1].stale);
    TEST_ASSERT_FALSE(l.e[1].in_use);
    TEST_ASSERT_EQUAL_STRING("Codex", l.e[3].label);
    TEST_ASSERT_TRUE(l.e[3].codex);
    TEST_ASSERT_EQUAL_INT16(0, l.e[3].weekly_pct);
    TEST_ASSERT_EQUAL_INT16(-1, l.e[3].fable_pct);
}

static void test_session_window_parsed(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse("{\"ma\":[{\"n\":\"P\",\"s\":40,\"sr\":120,\"w\":10,\"wr\":5}]}", &l));
    TEST_ASSERT_EQUAL_INT16(40, l.e[0].session_pct);
    TEST_ASSERT_EQUAL_INT16(120, l.e[0].session_reset_mins);
}

static void test_spaced_json_is_a_list(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse("{ \"ma\" : [ { \"n\" : \"P\" , \"w\" : 5 } ] }", &l));
    TEST_ASSERT_EQUAL_UINT8(1, l.n);
    TEST_ASSERT_EQUAL_INT16(5, l.e[0].weekly_pct);
    TEST_ASSERT_TRUE(account_list_parse("{ \"ma\" : [ ] }", &l));
    TEST_ASSERT_FALSE(account_list_parse("{\"ok\":true,\"m\":\"ma\"}", &l));
}

static void test_non_list_json_is_not_a_list(void) {
    AccountList l = {};
    l.n = 7;
    TEST_ASSERT_FALSE(account_list_parse("{\"ok\":true,\"w\":5}", &l));
    TEST_ASSERT_FALSE(account_list_parse("{\"ma\":5}", &l));
    TEST_ASSERT_FALSE(account_list_parse("not json", &l));
    TEST_ASSERT_EQUAL_UINT8(7, l.n);   // untouched
}

static void test_missing_w_is_unknown(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse(FOUR, &l));
    TEST_ASSERT_EQUAL_STRING("Dev", l.e[2].label);
    TEST_ASSERT_EQUAL_INT16(-1, l.e[2].weekly_pct);
    TEST_ASSERT_EQUAL_INT16(-1, l.e[2].weekly_reset_mins);
}

static void test_label_truncated_ascii(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse("{\"ma\":[{\"n\":\"abcdefghijklmnopqrst\"},{\"n\":\"caf\xC3\xA9\"}]}", &l));
    TEST_ASSERT_EQUAL_STRING("abcdefghijkl", l.e[0].label);
    TEST_ASSERT_EQUAL_STRING("caf??", l.e[1].label);
}

static void test_extra_entries_ignored(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse(
        "{\"ma\":[{\"n\":\"a\"},{\"n\":\"b\"},{\"n\":\"c\"},{\"n\":\"d\"},{\"n\":\"e\"},{\"n\":\"f\"}]}", &l));
    TEST_ASSERT_EQUAL_UINT8(MA_MAX, l.n);
    TEST_ASSERT_EQUAL_STRING("d", l.e[3].label);
}

static void test_ttl_expires_list(void) {
    AccountList l = {};
    account_list_parse(FOUR, &l);
    account_list_set(&l, 0);
    TEST_ASSERT_NOT_NULL(account_list_live(MA_TTL_MS - 1));
    TEST_ASSERT_EQUAL_UINT8(4, account_list_live(1000)->n);
    TEST_ASSERT_NULL(account_list_live(MA_TTL_MS + 1));
}

static void test_clear_drops_list(void) {
    AccountList l = {};
    account_list_parse(FOUR, &l);
    account_list_set(&l, 100);
    account_list_clear();
    TEST_ASSERT_NULL(account_list_live(200));
}

static void test_an_empty_list_drops_the_live_one(void) {
    AccountList l = {};
    account_list_parse(FOUR, &l);
    account_list_set(&l, 100);
    AccountList empty = {};
    TEST_ASSERT_TRUE(account_list_parse("{\"ma\":[]}", &empty));
    account_list_set(&empty, 150);
    TEST_ASSERT_NULL(account_list_live(200));
}

static void test_none_at_boot(void) { TEST_ASSERT_NULL(account_list_live(0)); }

static void test_millis_wraparound(void) {
    AccountList l = {};
    account_list_parse(FOUR, &l);
    account_list_set(&l, 0xFFFFFF00UL);
    TEST_ASSERT_NOT_NULL(account_list_live(0x100UL));
}

static void test_display_clamps_only_the_track(void) {
    AccountList l{};
    TEST_ASSERT_TRUE(account_list_parse(R"({"ma":[{"w":112}]})", &l));
    TEST_ASSERT_EQUAL_INT(112, l.e[0].weekly_pct);
    TEST_ASSERT_EQUAL_INT(0, 100 - bounded_pct(l.e[0].weekly_pct));
    TEST_ASSERT_EQUAL_INT(37, bounded_pct(37));
    TEST_ASSERT_EQUAL_INT(0, bounded_pct(-1));
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_display_clamps_only_the_track);
    RUN_TEST(test_parses_three_claude_and_codex);
    RUN_TEST(test_session_window_parsed);
    RUN_TEST(test_spaced_json_is_a_list);
    RUN_TEST(test_non_list_json_is_not_a_list);
    RUN_TEST(test_missing_w_is_unknown);
    RUN_TEST(test_label_truncated_ascii);
    RUN_TEST(test_extra_entries_ignored);
    RUN_TEST(test_ttl_expires_list);
    RUN_TEST(test_clear_drops_list);
    RUN_TEST(test_an_empty_list_drops_the_live_one);
    RUN_TEST(test_none_at_boot);
    RUN_TEST(test_millis_wraparound);
    return UNITY_END();
}
