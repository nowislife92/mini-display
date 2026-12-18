// Board v2 writes: chats, Desk Status, night clock, brightness, icons.
//   pio test -d firmware -e native -f test_board_v2
#include <unity.h>
#include <initializer_list>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "board_v2.h"
#include "icon_store.h"
#include "multi_account.h"
#include "night.h"

static uint8_t* icon_mem = nullptr;
static char evicted[8][ICON_KEY_MAX + 1];
static int evicted_n = 0;
static void on_evict(const char* key) {
    if (evicted_n < 8) { strncpy(evicted[evicted_n], key, ICON_KEY_MAX); evicted[evicted_n][ICON_KEY_MAX] = 0; }
    evicted_n++;
}

void setUp(void) {
    if (!icon_mem) icon_mem = (uint8_t*)malloc(ICON_STORE_BYTES(ICON_SLOTS_MAX));
    icon_store_init(icon_mem, ICON_STORE_BYTES(ICON_SLOTS_MAX));
    icon_store_on_evict(on_evict);
    evicted_n = 0;
}
void tearDown(void) {}

// ---- classify ---------------------------------------------------------------

static void test_classify_each_kind(void) {
    TEST_ASSERT_EQUAL(W_MINI, v2_classify(R"({"md":{"used":true,"sounds":[0,2,7]}})"));
    TEST_ASSERT_EQUAL(W_WIFI, v2_classify(R"({"wifi" : {"forget":true}})"));
    TEST_ASSERT_EQUAL(W_NONE, v2_classify(R"({"mdx":"md","w":54,"other":{"wifi":1}})"));
    TEST_ASSERT_EQUAL(W_CHATS, v2_classify("{\"wc\":{\"r\":1,\"n\":0,\"c\":[]}}"));
    TEST_ASSERT_EQUAL(W_DESK,  v2_classify("{\"dk\":\"here\"}"));
    TEST_ASSERT_EQUAL(W_ICON,  v2_classify("{\"ic\":\"3f9a1c\",\"n\":0,\"of\":1,\"d\":\"AA==\"}"));
    TEST_ASSERT_EQUAL(W_NIGHT, v2_classify("{\"nc\":{\"on\":0}}"));
    TEST_ASSERT_EQUAL(W_BRIGHT, v2_classify("{\"br\":{\"d\":1}}"));
    TEST_ASSERT_EQUAL(W_LIST,  v2_classify("{\"ma\":[]}"));
    TEST_ASSERT_EQUAL(W_CHATS, v2_classify("{ \"wc\" : { \"r\" : 1 , \"c\" : [ ] } }"));
    TEST_ASSERT_EQUAL(W_NONE,  v2_classify("{\"s\":12,\"w\":40,\"ok\":true}"));
    TEST_ASSERT_EQUAL(W_NONE,  v2_classify("not json"));
    TEST_ASSERT_EQUAL(W_NONE,  v2_classify(nullptr));
}

static void test_classify_ignores_key_inside_string(void) {
    TEST_ASSERT_EQUAL(W_NONE, v2_classify("{\"m\":\"look: \\\"wc\\\" and \\\"dk\\\"\",\"s\":1}"));
    TEST_ASSERT_EQUAL(W_NONE, v2_classify("{\"x\":{\"wc\":{\"c\":[]}}}"));
}

// ---- chats ------------------------------------------------------------------

static const char* FOUR =
    "{\"wc\":{\"r\":7,\"n\":5,\"d\":1,\"c\":["
    "[\"a1b2c3d4\",\"Project_A\",\"dev\",\"Bugs & Testing\",\"3f9a1c\",\"PA\",\"0055ff\"],"
    "[\"b1b2c3d4\",\"Mini Display\",\"\",\"Board v2\",\"\",\"MD\",\"cc0000\"],"
    "[\"c1b2c3d4\",\"P3\",\"w3\",\"T3\",\"\",\"P3\",\"zzzzzz\"],"
    "[\"d1b2c3d4\",\"P4\",\"\",\"T4\",\"\",\"P4\",\"ffc400\"],"
    "[\"e1b2c3d4\",\"P5\",\"\",\"T5\",\"\",\"P5\",\"ffffff\"]]}}";

static void test_chats_parse_four_and_clear(void) {
    ChatList l = {};
    TEST_ASSERT_TRUE(chats_parse(FOUR, &l));
    TEST_ASSERT_EQUAL_UINT16(7, l.rev);
    TEST_ASSERT_EQUAL_UINT8(5, l.total);
    TEST_ASSERT_EQUAL_UINT8(4, l.n);           // the fifth is ignored
    TEST_ASSERT_TRUE(l.ding);
    TEST_ASSERT_EQUAL_STRING("a1b2c3d4", l.c[0].id);
    TEST_ASSERT_EQUAL_STRING("Project_A", l.c[0].proj);
    TEST_ASSERT_EQUAL_STRING("dev", l.c[0].ws);
    TEST_ASSERT_EQUAL_STRING("Bugs & Testing", l.c[0].title);
    TEST_ASSERT_EQUAL_STRING("3f9a1c", l.c[0].icon);
    TEST_ASSERT_EQUAL_STRING("PA", l.c[0].badge);
    TEST_ASSERT_EQUAL_HEX32(0x0055FF, l.c[0].badge_rgb);
    TEST_ASSERT_EQUAL_STRING("", l.c[1].ws);   // same as the project
    TEST_ASSERT_EQUAL_STRING("", l.c[1].icon);
    TEST_ASSERT_EQUAL_HEX32(0x555555, l.c[2].badge_rgb);   // bad colour: grey

    TEST_ASSERT_TRUE(chats_parse("{\"wc\":{\"r\":8,\"n\":0,\"c\":[]}}", &l));
    TEST_ASSERT_EQUAL_UINT8(0, l.n);
    TEST_ASSERT_EQUAL_UINT8(0, l.total);
    TEST_ASSERT_FALSE(l.ding);
    TEST_ASSERT_EQUAL_UINT16(8, l.rev);
}

static void test_chats_parse_truncates_and_ascii(void) {
    ChatList l = {};
    TEST_ASSERT_TRUE(chats_parse(
        "{\"wc\":{\"r\":1,\"n\":1,\"c\":[[\"a1b2c3d4\",\"A_project_name_that_is_long\","
        "\"a_long_workspace\",\"A title that goes on and on past the limit\",\"3f9a1c99\","
        "\"ABC\",\"0055ff\"]]}}", &l));
    TEST_ASSERT_EQUAL_STRING("a1b2c3d4", l.c[0].id);
    TEST_ASSERT_EQUAL_STRING("A_project_name_t", l.c[0].proj);
    TEST_ASSERT_EQUAL_STRING("a_long_works", l.c[0].ws);
    TEST_ASSERT_EQUAL_STRING("A title that goes on and on ", l.c[0].title);
    TEST_ASSERT_EQUAL_STRING("", l.c[0].icon);   // 8 digits: not a key
    TEST_ASSERT_EQUAL_STRING("AB", l.c[0].badge);
    TEST_ASSERT_TRUE(chats_parse("{\"wc\":{\"r\":1,\"n\":1,\"c\":[[\"a1b2c3d4\",\"Caf\xc3\xa9\",\"\",\"t\",\"\",\"C\",\"\"]]}}", &l));
    TEST_ASSERT_EQUAL_STRING("Caf??", l.c[0].proj);
}

static void test_chats_parse_rejects_others(void) {
    ChatList l = {};
    l.rev = 99;
    TEST_ASSERT_FALSE(chats_parse("{\"s\":1}", &l));
    TEST_ASSERT_FALSE(chats_parse("{\"wc\":[]}", &l));
    TEST_ASSERT_FALSE(chats_parse("{\"wc\":{\"r\":1}}", &l));   // no c
    TEST_ASSERT_FALSE(chats_parse("garbage", &l));
    TEST_ASSERT_EQUAL_UINT16(99, l.rev);
}

static void test_chats_skip_malformed_tuples(void) {
    ChatList l = {};
    TEST_ASSERT_TRUE(chats_parse(
        "{\"wc\":{\"r\":2,\"n\":5,\"c\":[[],[1,2,3],[\"a\"],[\"zzzzzzzz\",\"P\"],"
        "[\"a1b2c3d4\",\"Ok\",\"\",\"Title\",\"nothex\",\"OK\",\"0055ff\"],{\"x\":1},\"str\"]}}", &l));
    TEST_ASSERT_EQUAL_UINT8(1, l.n);
    TEST_ASSERT_EQUAL_STRING("a1b2c3d4", l.c[0].id);
    TEST_ASSERT_EQUAL_STRING("", l.c[0].icon);          // not a key: initials
    TEST_ASSERT_EQUAL_UINT8(5, l.total);
}

static const char* WORST = R"JSON({"wc":{"r":65535,"n":255,"d":1,"c":[["a1b2c3d4","Project_Alpha_01","workspace_01","\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\","3f9a1c","PA","0055ff"],["e5f6a7b8","Project_Beta__02","workspace_02","\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\","","PB","cc0000"],["c9d0e1f2","Project_Gamma_03","","Long title with \"quotes\" ok","7d2e4b","PG","ffc400"],["a3b4c5d6","Project_Delta_04","workspace_04","\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\","","PD","8a8a8a"]]}})JSON";

static void test_chats_parse_worst_case_fixture(void) {
    TEST_ASSERT_LESS_OR_EQUAL_size_t(480, strlen(WORST));
    TEST_ASSERT_EQUAL(W_CHATS, v2_classify(WORST));
    ChatList l = {};
    TEST_ASSERT_TRUE(chats_parse(WORST, &l));
    TEST_ASSERT_EQUAL_UINT8(4, l.n);
    TEST_ASSERT_EQUAL_UINT16(65535, l.rev);
    TEST_ASSERT_EQUAL_UINT8(255, l.total);
    TEST_ASSERT_EQUAL_STRING("a3b4c5d6", l.c[3].id);
    TEST_ASSERT_EQUAL_STRING("7d2e4b", l.c[2].icon);
    TEST_ASSERT_EQUAL_STRING("Long title with \"quotes\" ok", l.c[2].title);
    TEST_ASSERT_EQUAL_STRING("\"\\\"\\", l.c[0].title + 20);   // the escapes come through
    const int trimmed[] = { 0, 1, 3 };
    for (int i : trimmed) TEST_ASSERT_EQUAL_size_t(24, strlen(l.c[i].title));   // cut by the app's 480-byte budget (the fixture's own length)
    TEST_ASSERT_EQUAL_STRING("workspace_01", l.c[0].ws);
    TEST_ASSERT_EQUAL_STRING("", l.c[2].ws);
    TEST_ASSERT_EQUAL_STRING("Project_Delta_04", l.c[3].proj);
}

static void test_chats_expire_after_90s(void) {
    ChatList l = {};
    chats_parse(FOUR, &l);
    l.heard_ms = 0xFFFFF000UL;
    TEST_ASSERT_TRUE(chats_fresh(&l, (uint32_t)(0xFFFFF000UL + CHAT_TTL_MS)));      // across the wrap
    TEST_ASSERT_FALSE(chats_fresh(&l, (uint32_t)(0xFFFFF000UL + CHAT_TTL_MS + 1)));
    TEST_ASSERT_FALSE(chats_fresh(nullptr, 0));
    l.n = 0;
    TEST_ASSERT_FALSE(chats_fresh(&l, 0xFFFFF000UL));   // nothing to show
}

// ---- desk, night, brightness -----------------------------------------------

static void test_desk_parse_values(void) {
    DeskState d = {};
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"phone\"}", &d));
    TEST_ASSERT_EQUAL_STRING("phone", d.state);
    TEST_ASSERT_FALSE(d.pending);
    TEST_ASSERT_FALSE(d.failed);
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"here\"}", &d));
    TEST_ASSERT_EQUAL_STRING("here", d.state);
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"away\"}", &d));
    TEST_ASSERT_EQUAL_STRING("away", d.state);
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"\"}", &d));
    TEST_ASSERT_EQUAL_STRING("", d.state);
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"lunch\"}", &d));
    TEST_ASSERT_EQUAL_STRING("", d.state);
    TEST_ASSERT_FALSE(desk_parse("{\"dk\":3}", &d));
    TEST_ASSERT_FALSE(desk_parse("{\"s\":1}", &d));
}

static void test_desk_pending_and_failed(void) {
    DeskState d = {};
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"away\",\"p\":1}", &d));
    TEST_ASSERT_TRUE(d.pending);
    TEST_ASSERT_FALSE(d.failed);
    TEST_ASSERT_TRUE(desk_parse("{\"dk\":\"here\",\"f\":1}", &d));
    TEST_ASSERT_FALSE(d.pending);
    TEST_ASSERT_TRUE(d.failed);
    TEST_ASSERT_EQUAL_STRING("here", d.state);
}

static void test_night_parse(void) {
    NightCmd n = {};
    TEST_ASSERT_TRUE(night_parse("{\"nc\":{\"on\":1,\"t\":1765740000,\"z\":-300,\"f\":12,\"s\":0,\"q\":1}}", &n));
    TEST_ASSERT_TRUE(n.on);
    TEST_ASSERT_EQUAL_INT64(1765740000LL, n.epoch);
    TEST_ASSERT_EQUAL_INT16(-300, n.utc_off_min);
    TEST_ASSERT_EQUAL_UINT8(12, n.fmt);
    TEST_ASSERT_EQUAL_UINT8(0, n.style);
    TEST_ASSERT_TRUE(n.quiet_signals);
    TEST_ASSERT_TRUE(night_parse("{\"nc\":{\"on\":0}}", &n));
    TEST_ASSERT_FALSE(n.on);
    TEST_ASSERT_FALSE(night_parse("{\"nc\":{\"on\":1,\"z\":0}}", &n));   // on without t
    TEST_ASSERT_TRUE(night_parse("{\"nc\":{\"on\":1,\"t\":5,\"f\":7,\"s\":9}}", &n));
    TEST_ASSERT_EQUAL_UINT8(12, n.fmt);     // unknown format: 12
    TEST_ASSERT_EQUAL_UINT8(0, n.style);    // unknown style: Sans
    TEST_ASSERT_FALSE(n.quiet_signals);
    TEST_ASSERT_FALSE(night_parse("{\"nc\":1}", &n));
}

static void test_night_seeds_clock(void) {
    NightCmd n = {};
    TEST_ASSERT_TRUE(night_parse("{\"nc\":{\"on\":1,\"t\":1765747440,\"z\":-300,\"f\":12}}", &n));
    char hm[6], ap[3], date[NIGHT_DATE_SIZE];
    // 2025-12-14 21:24:00 UTC is 16:24 at UTC-5.
    night_format(n.epoch, n.utc_off_min, n.fmt, hm, ap, date);
    TEST_ASSERT_EQUAL_STRING("4:24", hm);
    TEST_ASSERT_EQUAL_STRING("PM", ap);
    TEST_ASSERT_EQUAL_STRING("Sunday, December 14", date);
}

static void test_night_format_12_and_24(void) {
    char hm[6], ap[3], date[NIGHT_DATE_SIZE];
    night_format(0, 0, 24, hm, ap, date);              // 1970-01-01 00:00 UTC, a Thursday
    TEST_ASSERT_EQUAL_STRING("00:00", hm);
    TEST_ASSERT_EQUAL_STRING("", ap);
    TEST_ASSERT_EQUAL_STRING("Thursday, January 1", date);
    night_format(0, 0, 12, hm, ap, date);
    TEST_ASSERT_EQUAL_STRING("12:00", hm);
    TEST_ASSERT_EQUAL_STRING("AM", ap);
    night_format(12 * 3600 + 5 * 60, 0, 12, hm, ap, date);
    TEST_ASSERT_EQUAL_STRING("12:05", hm);
    TEST_ASSERT_EQUAL_STRING("PM", ap);
    night_format(-60, 0, 24, hm, ap, date);            // a minute before the epoch
    TEST_ASSERT_EQUAL_STRING("23:59", hm);
    TEST_ASSERT_EQUAL_STRING("Wednesday, December 31", date);
    night_format(1709164800LL, 0, 24, hm, ap, date);   // 2024-02-29, a leap day
    TEST_ASSERT_EQUAL_STRING("Thursday, February 29", date);
    night_format(1790773080LL, 0, 12, hm, ap, date);
    TEST_ASSERT_EQUAL_STRING("Wednesday, September 30", date);
    TEST_ASSERT_EQUAL_STRING("12:58", hm);
    TEST_ASSERT_EQUAL_STRING("PM", ap);
}

#include "auto_brightness.h"
static void test_clock_settings_survive_restart() {
    NightCmd n{};
    TEST_ASSERT_TRUE(night_parse(R"({"nc":{"on":0,"f":12,"t":1800000000,"s":2,"q":1,"hours":[1320,360]}})", &n));
    ClockPreferences restored;
    auto written = n.prefs();
    memcpy(&restored, &written, sizeof(written));
    TEST_ASSERT_TRUE(restored.valid());
    TEST_ASSERT_EQUAL(12, restored.fmt);
    n.style = 0;  // old style field has no effect and is not persisted
    TEST_ASSERT_EQUAL(1, restored.signals);
    TEST_ASSERT_TRUE(restored.quiet(1320));
    TEST_ASSERT_TRUE(restored.quiet(359));
    TEST_ASSERT_FALSE(restored.quiet(360));
    TEST_ASSERT_FALSE(restored.quiet(1319));
    n.on = true;
    n.epoch += 123456;
    TEST_ASSERT_TRUE(restored == n.prefs()); // no flash writes for time or lock
    TEST_ASSERT_TRUE(night_parse(R"({"nc":{"hours":[90,120]}})", &n));
    TEST_ASSERT_TRUE(n.prefs().quiet(90));
    TEST_ASSERT_FALSE(n.prefs().quiet(120));
    TEST_ASSERT_TRUE(night_parse(R"({"nc":{"hours":[0,0]}})", &n));
    TEST_ASSERT_FALSE(n.prefs().quiet(0));
    TEST_ASSERT_FALSE(night_parse(R"({"nc":{"hours":[2,1440]}})", &n));
    TEST_ASSERT_FALSE(night_parse(R"({"nc":{"hours":[-1,2]}})", &n));
}

static void test_follow_mac_hold() {
    BrightnessSettings b;
    int8_t d,n,m,s;
    TEST_ASSERT_TRUE(bright_parse(R"({"br":{"d":6,"n":1,"mode":0,"mac":4}})",&d,&n,&m,&s));
    b.receive(d,n,m,s,true,0);
    TEST_ASSERT_EQUAL(4,b.resolve(false,true));
    b.receive(d,n,m,-1,false,0);
    TEST_ASSERT_EQUAL(4,b.resolve(false,false));
    TEST_ASSERT_EQUAL(0,b.mode);
    TEST_ASSERT_EQUAL(1,b.resolve(true,true));
    b.press(false,false);
    TEST_ASSERT_EQUAL(5,b.day);
    TEST_ASSERT_EQUAL(2,b.mode);
    TEST_ASSERT_TRUE(daylight_at(80,360));
    TEST_ASSERT_FALSE(daylight_at(80,1080));
}

static void test_brightness_pending_replay() {
    BrightnessSettings b;
    b.receive(9,3,1,-1,true,0);
    b.press(false,true);
    TEST_ASSERT_EQUAL(2,b.mode);
    TEST_ASSERT_EQUAL(0,b.day);
    auto old = b.revision;
    b.press(true,false);
    BrightnessSettings restored;
    memcpy(&restored,&b,sizeof(b));
    TEST_ASSERT_TRUE(restored.valid());
    restored.receive(9,3,1,-1,false,0);
    TEST_ASSERT_EQUAL(0,restored.day);
    TEST_ASSERT_EQUAL(4,restored.night);
    restored.receive(0,4,2,-1,false,old);
    TEST_ASSERT_EQUAL(3,restored.pending);
    restored.receive(0,4,2,-1,false,b.revision);
    TEST_ASSERT_EQUAL(0,restored.pending);
    restored.press(true,true);
    restored.receive(7,2,0,6,false,0);
    TEST_ASSERT_EQUAL(6,restored.resolve(false,false));
    TEST_ASSERT_EQUAL(5,restored.night);
    uint32_t ack;
    int8_t d,n;
    TEST_ASSERT_TRUE(bright_parse(R"({"br":{"ack":3,"n":5}})", &d,&n,nullptr,nullptr,&ack));
    TEST_ASSERT_EQUAL(3,ack);
}

static void test_brightness_newer_mac_edit() {
    for (int dropped = 0; dropped <= 1; ++dropped) {
        BrightnessSettings b;
        b.revision = 30;
        b.press(false, true);
        TEST_ASSERT_EQUAL(31, b.revision);
        if (dropped) {
            // First receipt lost. Another reconnect write is already in flight.
            b.receive(2, 1, 0, 2, true, 0);
            b.receive(7, 1, 2, -1, true, 30);
            TEST_ASSERT_EQUAL(9, b.day);
            TEST_ASSERT_EQUAL(1, b.pending);
        }
        b.receive(3, 1, 2, -1, true, 31);
        TEST_ASSERT_EQUAL(0, b.pending);
        TEST_ASSERT_EQUAL(3, b.day);
        b.press(true, false);
        b.receive(6, 7, 1, -1, false, 32);
        TEST_ASSERT_EQUAL(0, b.pending);
        TEST_ASSERT_EQUAL(7, b.night);
        TEST_ASSERT_EQUAL(1, b.mode);
    }
}
static void test_monitor_step_flash_wear() {
    StableMonitorStep m;
    BrightnessSettings b;
    b.receive(8, 1, 0, 4, true, 0);
    TEST_ASSERT_EQUAL(4, b.resolve(false,true));
    m.changed = 500;
    TEST_ASSERT_FALSE(m.ready(4,60499));
    m.changed = 60500;
    TEST_ASSERT_FALSE(m.ready(5,60501));
    TEST_ASSERT_TRUE(m.ready(5,120500));
    m.stable = 5;
    TEST_ASSERT_FALSE(m.ready(5,220500));
    m.changed = UINT32_MAX - 500;
    TEST_ASSERT_TRUE(m.ready(8,60000));
}

static void test_bright_parse_partial(void) {
    int8_t d = 9, n = 9;
    TEST_ASSERT_TRUE(bright_parse("{\"br\":{\"d\":2,\"n\":0}}", &d, &n));
    TEST_ASSERT_EQUAL_INT8(2, d);
    TEST_ASSERT_EQUAL_INT8(0, n);
    TEST_ASSERT_TRUE(bright_parse("{\"br\":{\"n\":3}}", &d, &n));
    TEST_ASSERT_EQUAL_INT8(-1, d);
    TEST_ASSERT_EQUAL_INT8(3, n);
    TEST_ASSERT_TRUE(bright_parse("{\"br\":{\"d\":10,\"n\":-2}}", &d, &n));
    TEST_ASSERT_EQUAL_INT8(-1, d);
    TEST_ASSERT_EQUAL_INT8(-1, n);
    TEST_ASSERT_FALSE(bright_parse("{\"br\":2}", &d, &n));
}

static void test_bright_levels(void) {
    // One scale of ten for day and night, readable at its dimmest.
    TEST_ASSERT_EQUAL(10, BRIGHT_LEVELS);
    TEST_ASSERT_EQUAL_UINT8(10, bright_level(false, 0));
    TEST_ASSERT_EQUAL_UINT8(10, bright_level(true, 0));
    TEST_ASSERT_EQUAL_UINT8(255, bright_level(true, 9));
    TEST_ASSERT_EQUAL_UINT8(255, bright_level(false, 9));   // clamped
    for (uint8_t i = 1; i < BRIGHT_LEVELS; i++) TEST_ASSERT_TRUE(bright_level(false, i) > bright_level(false, i - 1));
}

static void test_night_manual_holds_until_transition(void) {
    NightState s = {};
    s = night_from_app(s, true);                       // first word: locked
    TEST_ASSERT_TRUE(s.on);
    s = night_toggle(s);                               // owner turns it off by hand
    TEST_ASSERT_FALSE(s.on);
    TEST_ASSERT_TRUE(s.manual);
    s = night_from_app(s, true);                       // repeat (reconnect): manual holds
    TEST_ASSERT_FALSE(s.on);
    s = night_from_app(s, false);                      // unlock: a transition
    TEST_ASSERT_FALSE(s.on);
    TEST_ASSERT_FALSE(s.manual);
    s = night_toggle(s);                               // on by hand while unlocked
    TEST_ASSERT_TRUE(s.on);
    s = night_from_app(s, false);                      // repeat
    TEST_ASSERT_TRUE(s.on);
    s = night_from_app(s, true);                       // lock
    TEST_ASSERT_TRUE(s.on);
    TEST_ASSERT_FALSE(s.manual);
    s = night_from_app(s, false);                      // unlock: off
    TEST_ASSERT_FALSE(s.on);
}

static void test_night_drift_bounded_and_slow(void) {
    int16_t x0, y0, x, y;
    bool moved = false;
    night_drift(0, &x0, &y0);
    for (uint32_t m = 0; m < 24 * 60; m++) {
        night_drift(m, &x, &y);
        TEST_ASSERT_TRUE(x >= -NIGHT_DRIFT_PX && x <= NIGHT_DRIFT_PX);
        TEST_ASSERT_TRUE(y >= -NIGHT_DRIFT_PX && y <= NIGHT_DRIFT_PX);
        int16_t px, py;
        night_drift(m - m % NIGHT_DRIFT_MIN, &px, &py);   // steady within a step
        TEST_ASSERT_EQUAL_INT16(px, x);
        TEST_ASSERT_EQUAL_INT16(py, y);
        if (x != x0 || y != y0) moved = true;
    }
    TEST_ASSERT_TRUE(moved);
    // Successive steps move by at most a few pixels (no jumps across the screen).
    for (uint32_t m = 0; m < 24 * 60; m += NIGHT_DRIFT_MIN) {
        int16_t ax, ay, bx, by;
        night_drift(m, &ax, &ay);
        night_drift(m + NIGHT_DRIFT_MIN, &bx, &by);
        TEST_ASSERT_TRUE(abs(ax - bx) <= 2 && abs(ay - by) <= 2);
    }
}

// ---- base64 and icons ------------------------------------------------------

static void test_b64_roundtrip_and_bad_input(void) {
    uint8_t out[16];
    TEST_ASSERT_EQUAL_size_t(5, b64_decode("aGVsbG8=", out, sizeof(out)));
    TEST_ASSERT_EQUAL_MEMORY("hello", out, 5);
    TEST_ASSERT_EQUAL_size_t(5, b64_decode("aGVsbG8", out, sizeof(out)));   // no padding
    TEST_ASSERT_EQUAL_size_t(6, b64_decode("AAEC/f7/", out, sizeof(out)));
    const uint8_t want[] = { 0x00, 0x01, 0x02, 0xFD, 0xFE, 0xFF };
    TEST_ASSERT_EQUAL_MEMORY(want, out, 6);
    TEST_ASSERT_EQUAL_size_t(0, b64_decode("aGV$bG8=", out, sizeof(out)));
    TEST_ASSERT_EQUAL_size_t(0, b64_decode("aGVsbG8=", out, 4));             // too small
    TEST_ASSERT_EQUAL_size_t(0, b64_decode("a", out, sizeof(out)));
    TEST_ASSERT_EQUAL_size_t(0, b64_decode("", out, sizeof(out)));
    TEST_ASSERT_EQUAL_size_t(0, b64_decode("aGVsbG8=aGVs", out, sizeof(out)));   // data after padding
}

static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

static void b64_encode(const uint8_t* in, size_t n, char* out) {
    size_t o = 0;
    for (size_t i = 0; i < n; i += 3) {
        uint32_t v = (uint32_t)in[i] << 16;
        if (i + 1 < n) v |= (uint32_t)in[i + 1] << 8;
        if (i + 2 < n) v |= in[i + 2];
        out[o++] = B64[(v >> 18) & 63];
        out[o++] = B64[(v >> 12) & 63];
        out[o++] = i + 1 < n ? B64[(v >> 6) & 63] : '=';
        out[o++] = i + 2 < n ? B64[v & 63] : '=';
    }
    out[o] = 0;
}

// Send a whole icon whose bytes are all `fill`, in 270-byte chunks (360 base64).
static bool send_icon(const char* key, uint8_t fill, int skip_chunk = -1, int stop_after = -1) {
    static uint8_t icon[ICON_BYTES];
    memset(icon, fill, sizeof(icon));
    const int per = 270, of = (ICON_BYTES + per - 1) / per;
    bool done = false;
    for (int n = 0; n < of; n++) {
        if (n == stop_after) break;
        if (n == skip_chunk) continue;
        const int len = (n + 1) * per > ICON_BYTES ? ICON_BYTES - n * per : per;
        char b64[400], json[480];
        b64_encode(icon + n * per, (size_t)len, b64);
        snprintf(json, sizeof(json), "{\"ic\":\"%s\",\"n\":%d,\"of\":%d,\"d\":\"%s\"}", key, n, of, b64);
        TEST_ASSERT_LESS_OR_EQUAL_size_t(500, strlen(json));
        done = icon_chunk(json);
    }
    return done;
}

static void test_icon_assembles_15_chunks(void) {
    TEST_ASSERT_EQUAL_UINT8(ICON_SLOTS_MAX, icon_slots());
    TEST_ASSERT_TRUE(send_icon("3f9a1c", 0xAB));
    const uint8_t* p = icon_get("3f9a1c");
    TEST_ASSERT_NOT_NULL(p);
    TEST_ASSERT_EQUAL_HEX8(0xAB, p[0]);
    TEST_ASSERT_EQUAL_HEX8(0xAB, p[ICON_BYTES - 1]);
    TEST_ASSERT_NULL(icon_get("000000"));
    TEST_ASSERT_NULL(icon_get(""));
}

static void test_icon_out_of_order_rejected(void) {
    TEST_ASSERT_FALSE(send_icon("3f9a1c", 0x11, 3));
    TEST_ASSERT_NULL(icon_get("3f9a1c"));
    TEST_ASSERT_FALSE(icon_chunk("{\"ic\":\"3f9a1c\",\"n\":0,\"of\":15,\"d\":\"$$$$\"}"));
    TEST_ASSERT_FALSE(icon_chunk("{\"ic\":\"3f9a1c\",\"n\":0,\"of\":99,\"d\":\"AAAA\"}"));   // wrong total
    TEST_ASSERT_TRUE(send_icon("3f9a1c", 0x22));   // a clean resend still lands
    TEST_ASSERT_EQUAL_HEX8(0x22, icon_get("3f9a1c")[100]);
}

// One raw chunk of `bytes` bytes of `fill`.
static bool chunk(const char* key, int n, int of, size_t bytes, uint8_t fill) {
    static uint8_t raw[300];
    char b64[420], json[500];
    memset(raw, fill, sizeof(raw));
    b64_encode(raw, bytes, b64);
    snprintf(json, sizeof(json), "{\"ic\":\"%s\",\"n\":%d,\"of\":%d,\"d\":\"%s\"}", key, n, of, b64);
    return icon_chunk(json);
}

static void test_icon_stream_failures(void) {
    // Another key mid-stream drops the partial icon.
    chunk("aaaaaa", 0, 15, 270, 1);
    chunk("bbbbbb", 1, 15, 270, 1);
    for (int n = 2; n < 15; n++) chunk("aaaaaa", n, 15, n == 14 ? ICON_BYTES - 14 * 270 : 270, 1);
    TEST_ASSERT_NULL(icon_get("aaaaaa"));
    // A different total mid-stream drops it too.
    chunk("aaaaaa", 0, 15, 270, 1);
    TEST_ASSERT_FALSE(chunk("aaaaaa", 1, 16, 270, 1));
    for (int n = 2; n < 15; n++) chunk("aaaaaa", n, 15, n == 14 ? ICON_BYTES - 14 * 270 : 270, 1);
    TEST_ASSERT_NULL(icon_get("aaaaaa"));
    // n = 0 again mid-stream starts over, and that run completes.
    for (int n = 0; n < 5; n++) chunk("cccccc", n, 15, 270, 2);
    bool done = false;
    for (int n = 0; n < 15; n++) done = chunk("cccccc", n, 15, n == 14 ? ICON_BYTES - 14 * 270 : 270, 3);
    TEST_ASSERT_TRUE(done);
    TEST_ASSERT_EQUAL_HEX8(3, icon_get("cccccc")[0]);
    // More bytes than an icon holds: dropped, nothing written past the end.
    for (int n = 0; n < 14; n++) chunk("dddddd", n, 15, 270, 4);
    TEST_ASSERT_FALSE(chunk("dddddd", 14, 15, 270, 4));   // 15 * 270 > 3888
    TEST_ASSERT_NULL(icon_get("dddddd"));
    // Too few bytes: completes nothing.
    TEST_ASSERT_FALSE(chunk("eeeeee", 0, 1, 270, 5));
    TEST_ASSERT_NULL(icon_get("eeeeee"));
    // A key that isn't 6 hex is refused, even as a whole, well-formed stream.
    TEST_ASSERT_FALSE(chunk("zz", 0, 1, 270, 5));
    TEST_ASSERT_FALSE(send_icon("zzzzzz", 6));
    TEST_ASSERT_NULL(icon_get("zzzzzz"));
}

static void test_icon_reset_tells_the_ui(void) {
    send_icon("aaaaaa", 1);
    send_icon("bbbbbb", 2);
    evicted_n = 0;
    icon_reset();
    TEST_ASSERT_EQUAL_INT(2, evicted_n);
}

static void test_all_pinned_keeps_them(void) {
    icon_store_init(icon_mem, ICON_STORE_BYTES(2));
    send_icon("aaaaaa", 1);
    send_icon("bbbbbb", 2);
    const char* pins[] = { "aaaaaa", "bbbbbb" };
    icon_pin(pins, 2);
    evicted_n = 0;
    TEST_ASSERT_FALSE(send_icon("cccccc", 3));   // nowhere to put it
    TEST_ASSERT_EQUAL_INT(0, evicted_n);
    TEST_ASSERT_NOT_NULL(icon_get("aaaaaa"));
    TEST_ASSERT_NOT_NULL(icon_get("bbbbbb"));
    icon_pin(nullptr, 0);
}

static void test_partial_icon_dropped_on_reset(void) {
    TEST_ASSERT_TRUE(send_icon("aaaaaa", 0x01));
    TEST_ASSERT_FALSE(send_icon("bbbbbb", 0x02, -1, 7));   // half sent
    icon_reset();
    TEST_ASSERT_NULL(icon_get("aaaaaa"));
    // The rest of bbbbbb, after the reset, completes nothing.
    char b64[400], json[480];
    uint8_t chunk[270];
    memset(chunk, 0x02, sizeof(chunk));
    b64_encode(chunk, sizeof(chunk), b64);
    for (int n = 7; n < 15; n++) {
        snprintf(json, sizeof(json), "{\"ic\":\"bbbbbb\",\"n\":%d,\"of\":15,\"d\":\"%s\"}", n, b64);
        TEST_ASSERT_FALSE(icon_chunk(json));
    }
    TEST_ASSERT_NULL(icon_get("bbbbbb"));
}

static void test_icon_lru_keeps_8(void) {
    char key[7];
    for (int i = 0; i < 9; i++) {
        snprintf(key, sizeof(key), "00000%d", i);
        TEST_ASSERT_TRUE(send_icon(key, (uint8_t)i));
    }
    TEST_ASSERT_NULL(icon_get("000000"));          // the oldest went
    TEST_ASSERT_EQUAL_INT(1, evicted_n);
    TEST_ASSERT_EQUAL_STRING("000000", evicted[0]);
    TEST_ASSERT_NOT_NULL(icon_get("000001"));      // touched: now the newest use
    TEST_ASSERT_TRUE(send_icon("00000a", 0x0A));
    TEST_ASSERT_NOT_NULL(icon_get("000001"));
    TEST_ASSERT_NULL(icon_get("000002"));
}

static void test_icon_pinned_not_evicted(void) {
    char key[7];
    for (int i = 0; i < 8; i++) {
        snprintf(key, sizeof(key), "00000%d", i);
        send_icon(key, (uint8_t)i);
    }
    const char* pins[] = { "000000", "000001" };
    icon_pin(pins, 2);
    TEST_ASSERT_TRUE(send_icon("00000a", 0x0A));
    TEST_ASSERT_TRUE(send_icon("00000b", 0x0B));
    TEST_ASSERT_NOT_NULL(icon_get("000000"));
    TEST_ASSERT_NOT_NULL(icon_get("000001"));
    TEST_ASSERT_NULL(icon_get("000002"));
    TEST_ASSERT_NULL(icon_get("000003"));
    TEST_ASSERT_EQUAL_INT(2, evicted_n);
    TEST_ASSERT_EQUAL_STRING("000002", evicted[0]);
    TEST_ASSERT_EQUAL_STRING("000003", evicted[1]);
    icon_pin(nullptr, 0);
}

static void test_icon_missing_rate_limited(void) {
    TEST_ASSERT_TRUE(icon_missing("3f9a1c", 1000));
    TEST_ASSERT_FALSE(icon_missing("3f9a1c", 1000 + ICON_ASK_MS - 1));
    TEST_ASSERT_TRUE(icon_missing("3f9a1c", 1000 + ICON_ASK_MS));
    TEST_ASSERT_TRUE(icon_missing("7d2e4b", 2000));     // another key, its own clock
    TEST_ASSERT_FALSE(icon_missing("", 5000));
    send_icon("3f9a1c", 0x01);
    TEST_ASSERT_FALSE(icon_missing("3f9a1c", 999999)); // held now
}

static void test_no_memory_no_slots(void) {
    icon_store_init(nullptr, 0);
    TEST_ASSERT_EQUAL_UINT8(0, icon_slots());
    TEST_ASSERT_FALSE(send_icon("3f9a1c", 0x01));
    TEST_ASSERT_NULL(icon_get("3f9a1c"));
    TEST_ASSERT_FALSE(icon_missing("3f9a1c", 0));      // nothing to ask for: initials
    icon_store_init(icon_mem, ICON_STORE_BYTES(2));
    TEST_ASSERT_EQUAL_UINT8(2, icon_slots());
}

// ---- the account list's expected-by-now % ------------------------------------

static void test_ma_expected_pct(void) {
    AccountList l = {};
    TEST_ASSERT_TRUE(account_list_parse("{\"ma\":[{\"n\":\"A\",\"w\":40,\"e\":57},{\"n\":\"B\",\"w\":3}]}", &l));
    TEST_ASSERT_EQUAL_INT16(57, l.e[0].expected_pct);
    TEST_ASSERT_EQUAL_INT16(-1, l.e[1].expected_pct);
}

#include "factory_gate.h"
static void test_factory_gate() {
    FactoryGate g;
    uint32_t t = UINT32_MAX - 5000;
    TEST_ASSERT_FALSE(g.chord(t,true,true,false,false));
    TEST_ASSERT_FALSE(g.chord(t+9999,true,true,false,false));
    TEST_ASSERT_TRUE(g.chord(t+10000,true,true,false,true));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(t+10001,true,false));
    TEST_ASSERT_FALSE(g.ask(t+20000,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::Cancel,g.tick(t+40000,true,false));
    TEST_ASSERT_FALSE(g.chord(t+50000,true,true,false,false));
    TEST_ASSERT_FALSE(g.ask(10,true,false));
    TEST_ASSERT_TRUE(g.ask(11,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::Cancel,g.tick(20,true,true));
    TEST_ASSERT_TRUE(g.ask(50,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(51,true,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(450,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(451,true,false));
    g.shown = true;
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(452,true,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(453,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::Erase,g.tick(454,true,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(455,true,false));
    TEST_ASSERT_TRUE(g.ask(500,false,false));
    g.shown = true;
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(516,false,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(530,true,false));
    TEST_ASSERT_EQUAL(FactoryGate::None,g.tick(920,true,false));
    TEST_ASSERT_EQUAL(FactoryGate::Cancel,g.tick(921,true,true));
    TEST_ASSERT_EQUAL(W_FACTORY,v2_classify("{\"factory\":\"aa:bb:cc:dd:ee:ff\"}"));
    TEST_ASSERT_EQUAL(W_NONE,v2_classify("{\"payload\":{\"factory\":1}}"));
    TEST_ASSERT_FALSE(FactoryGate::matches("",""));
    TEST_ASSERT_FALSE(FactoryGate::matches("aa:bb:cc:dd:ee:ff","aa:bb:cc:dd:ee:aa"));
}

static void test_display_choices_survive_reboot() {
    for (uint8_t level=0; level<3; ++level) for (int i=0; i<8; ++i) {
        const DisplayChoices saved{bool(i&1), bool(i&2), bool(i&4), level};
        TEST_ASSERT_EQUAL(1, DisplayChoices::decode(0xa0 | i).sensitivity);
        const auto next = DisplayChoices::decode(saved.encode());
        TEST_ASSERT_EQUAL(level, next.sensitivity);
        TEST_ASSERT_EQUAL(saved.used, next.used);
        TEST_ASSERT_EQUAL(saved.knock, next.knock);
        TEST_ASSERT_EQUAL(saved.offline_clock, next.offline_clock);
    }
    for (int bad : {0, 0xff, 0x11}) {
        auto first = DisplayChoices::decode(bad);
        TEST_ASSERT_FALSE(first.used);
        TEST_ASSERT_TRUE(first.knock);
        TEST_ASSERT_TRUE(first.offline_clock);
    }
}

int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(test_factory_gate);
    RUN_TEST(test_classify_each_kind);
    RUN_TEST(test_classify_ignores_key_inside_string);
    RUN_TEST(test_chats_parse_four_and_clear);
    RUN_TEST(test_chats_parse_truncates_and_ascii);
    RUN_TEST(test_chats_parse_rejects_others);
    RUN_TEST(test_chats_skip_malformed_tuples);
    RUN_TEST(test_chats_parse_worst_case_fixture);
    RUN_TEST(test_chats_expire_after_90s);
    RUN_TEST(test_desk_parse_values);
    RUN_TEST(test_desk_pending_and_failed);
    RUN_TEST(test_display_choices_survive_reboot);
    RUN_TEST(test_night_parse);
    RUN_TEST(test_night_seeds_clock);
    RUN_TEST(test_night_format_12_and_24);
    RUN_TEST(test_follow_mac_hold);
    RUN_TEST(test_brightness_pending_replay);
    RUN_TEST(test_brightness_newer_mac_edit);
    RUN_TEST(test_monitor_step_flash_wear);
    RUN_TEST(test_clock_settings_survive_restart);
    RUN_TEST(test_bright_parse_partial);
    RUN_TEST(test_bright_levels);
    RUN_TEST(test_night_manual_holds_until_transition);
    RUN_TEST(test_night_drift_bounded_and_slow);
    RUN_TEST(test_b64_roundtrip_and_bad_input);
    RUN_TEST(test_icon_assembles_15_chunks);
    RUN_TEST(test_icon_out_of_order_rejected);
    RUN_TEST(test_icon_stream_failures);
    RUN_TEST(test_icon_reset_tells_the_ui);
    RUN_TEST(test_all_pinned_keeps_them);
    RUN_TEST(test_partial_icon_dropped_on_reset);
    RUN_TEST(test_icon_lru_keeps_8);
    RUN_TEST(test_icon_pinned_not_evicted);
    RUN_TEST(test_icon_missing_rate_limited);
    RUN_TEST(test_no_memory_no_slots);
    RUN_TEST(test_ma_expected_pct);
    return UNITY_END();
}
