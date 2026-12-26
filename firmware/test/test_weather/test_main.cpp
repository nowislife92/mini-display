#include <unity.h>
#include <stdlib.h>
#include <stdio.h>
#include "weather.h"
static const char* sample =
    R"f({"current":{"time":1797385500,"interval":900,"temperature_2m":13.7,"weather_code":55,"precipitation":0,"is_day":0},"hourly":{"time":[1797382800,1797386400,1797390000,1797393600,1797397200,1797400800,1797404400,1797408000,1797411600,1797415200,1797418800,1797422400,1797426000],"temperature_2m":[13.9,13.7,13.8,12.9,12.8,12.7,12.0,12.3,12.1,9.6,8.5,7.8,7.9],"weather_code":[53,51,61,51,53,53,55,3,51,3,51,53,51],"precipitation_probability":[55,70,68,63,81,82,61,29,30,14,11,6,10]},"minutely_15":{"time":[1797385500,1797386400,1797387300,1797388200],"rain":[0.3,0.3,0.0,0.0]},"daily":{"time":[1797310800,1797397200],"temperature_2m_max":[17.3,12.8],"temperature_2m_min":[12.7,0.6],"sunrise":[1797336766,1797423208],"sunset":[1797370167,1797456586]}})f";
void test_valid_and_expiry() {
    Forecast f{};
    TEST_ASSERT_TRUE(weather_decode(sample, f));
    TEST_ASSERT_EQUAL_INT(15, f.rain_in);
    TEST_ASSERT_EQUAL_INT(70, f.rain_chance);
    TEST_ASSERT_EQUAL_INT64(1797387300, f.rain_until);
    TEST_ASSERT_EQUAL_INT(45, weather_age(f, f.at + 2700));
    TEST_ASSERT_EQUAL_INT(-1, weather_age(f, f.at + 10800));
    TEST_ASSERT_EQUAL_INT(0, weather_sun(f, f.at));
    TEST_ASSERT_FALSE(weather_decode("{}", f));
    TEST_ASSERT_EQUAL_INT(137, f.now);
}
void test_heads_up_dedup() {
    Forecast f{};
    TEST_ASSERT_TRUE(weather_decode(sample, f));
    WeatherAlerts a;
    TEST_ASSERT_TRUE(a.check(f, f.at, 11) == WeatherNotice::Rain);
    TEST_ASSERT_TRUE(a.check(f, f.at + 5, 11) == WeatherNotice::None);
    f.tonight = 0;
    TEST_ASSERT_TRUE(a.check(f, f.at + 5, 18) == WeatherNotice::Freeze);
    TEST_ASSERT_TRUE(a.check(f, f.at + 500, 18) == WeatherNotice::None);
    f.dry = false;
    WeatherAlerts b;
    TEST_ASSERT_TRUE(b.check(f, f.at, 9) == WeatherNotice::None);
    TEST_ASSERT_TRUE(b.check(f, f.at + 2700, 18) == WeatherNotice::None);
}
void test_settings_limits() {
    WeatherOptions w{};
    int32_t v[] = {-9001, 0, 1, 1, 0};
    TEST_ASSERT_FALSE(weather_options(v, 5, w));
    v[0] = -1234;
    TEST_ASSERT_TRUE(weather_options(v, 5, w));
    TEST_ASSERT_EQUAL_INT(-1234, w.latitude);
    TEST_ASSERT_TRUE(weather_options(nullptr, 0, w));
    TEST_ASSERT_FALSE(w.enabled);
}
void test_148_pm_board_time_and_dst() {
    const char* old = getenv("TZ");
    char original[128] = {};
    if (old)
        snprintf(original, sizeof(original), "%s", old);
    setenv("TZ", "EST5EDT,M3.2.0,M11.1.0", 1);
    tzset();
    const int64_t header = 1797342500, utc = header + 5 * 3600, midnight = utc / 86400 * 86400 + 5 * 3600;
    struct tm t{};
    TEST_ASSERT_TRUE(weather_local(utc, utc, header, t));
    TEST_ASSERT_EQUAL_INT(13, t.tm_hour);
    TEST_ASSERT_EQUAL_INT(48, t.tm_min);
    TEST_ASSERT_TRUE(weather_local((utc / 3600 + 1) * 3600, utc, header, t));
    TEST_ASSERT_EQUAL_INT(14, t.tm_hour);
    TEST_ASSERT_TRUE(weather_local(midnight + 7 * 3600 + 720, utc, header, t));
    TEST_ASSERT_EQUAL_INT(7, t.tm_hour);
    TEST_ASSERT_EQUAL_INT(12, t.tm_min);
    TEST_ASSERT_TRUE(weather_local(midnight + 16 * 3600 + 1920, utc, header, t));
    TEST_ASSERT_EQUAL_INT(16, t.tm_hour);
    TEST_ASSERT_EQUAL_INT(32, t.tm_min);
    // Spring forward in New York, 2026-03-08. 01:00 EST is followed by 03:00 EDT.
    const int64_t march = 1772949600;
    TEST_ASSERT_TRUE(weather_local(march + 3600, march, march - 5 * 3600, t));
    TEST_ASSERT_EQUAL_INT(3, t.tm_hour);
    if (old)
        setenv("TZ", original, 1);
    else
        unsetenv("TZ");
    tzset();
}
void test_busy_notice_waits_and_relays_once() {
    WeatherDelivery d;
    d.begin(WeatherNotice::Rain, UINT32_MAX - 100);
    TEST_ASSERT_FALSE(d.relayed);
    d.relayed = true;
    d.finish(false, 8000);
    TEST_ASSERT_TRUE(d.notice == WeatherNotice::Rain);
    d.finish(true, 9000);
    TEST_ASSERT_TRUE(d.notice == WeatherNotice::None);
    d.begin(WeatherNotice::Freeze, 10000);
    TEST_ASSERT_FALSE(d.relayed || d.shown);
    // On the panel, but the Mac is still reconnecting.
    d.finish(true, 11000);
    TEST_ASSERT_TRUE(d.notice == WeatherNotice::Freeze && d.shown);
    d.finish(false, 40000);
    TEST_ASSERT_TRUE(d.notice == WeatherNotice::None);
}
int main() {
    UNITY_BEGIN();
    RUN_TEST(test_busy_notice_waits_and_relays_once);
    RUN_TEST(test_148_pm_board_time_and_dst);
    RUN_TEST(test_valid_and_expiry);
    RUN_TEST(test_heads_up_dedup);
    RUN_TEST(test_settings_limits);
    return UNITY_END();
}
