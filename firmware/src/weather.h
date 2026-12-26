#pragma once
#include <stdint.h>
#include <stddef.h>
#include <time.h>

struct WeatherHour {
    int64_t at;
    int16_t tenths;
    uint8_t code, chance;
};
struct Forecast {
    int64_t at, sunrise, sunset, tomorrow;
    int16_t now, high, low, tonight;
    int rain_in;
    int64_t rain_until, low_at;
    uint8_t rain_chance;
    uint8_t code;
    bool day, dry;
    WeatherHour hours[12];
};
struct WeatherOptions {
    int16_t latitude, longitude; // hundredths of a degree
    uint8_t enabled, celsius, board, mac;
};
enum class WeatherNotice : uint8_t { None, Rain, Freeze };
// Keep an otherwise timely heads-up while another screen owns the display.
// The Mac and the panel have independent delivery receipts.
struct WeatherDelivery {
    WeatherNotice notice = WeatherNotice::None;
    uint32_t started = 0;
    bool relayed = false, shown = false;
    void begin(WeatherNotice n, uint32_t now) {
        notice = n;
        started = now;
        relayed = shown = false;
    }
    // Over once the panel and the Mac both have it, or after half a minute.
    void finish(bool on_panel, uint32_t now) {
        shown |= on_panel;
        if ((shown && relayed) || uint32_t(now - started) >= 30000) notice = WeatherNotice::None;
    }
};
struct WeatherAlerts {
    bool rain_spell = false;
    int64_t last_freeze = 0, dry_since = 0;
    WeatherNotice check(const Forecast& f, int64_t now, int local_hour);
};
bool weather_decode(const char* json, Forecast& result);
bool weather_options(const int32_t* data, size_t n, WeatherOptions& result);
inline int weather_age(const Forecast& f, int64_t now) {
    if (!f.at || now < f.at || now - f.at >= 10800)
        return -1;
    return int((now - f.at) / 60);
}
inline int weather_sun(const Forecast& f, int64_t now) {
    if (!f.at || now < f.at || !f.sunrise || !f.sunset || now >= f.tomorrow)
        return -1;
    return now >= f.sunrise && now < f.sunset;
}
// Forecast timestamps are UTC. The board header holds local wall seconds.
bool weather_local(int64_t at, int64_t now, int64_t header_wall, struct tm& result);
int64_t weather_now();
// Install once before radio tasks begin. Never replace the allocator in flight.
void weather_tls_setup();
int64_t weather_status();
void weather_setup();
void weather_configure(const WeatherOptions& options);
bool weather_fetching();
void weather_tick();
const Forecast& weather_reading();
const WeatherOptions& weather_settings();
WeatherDelivery& weather_delivery();
void weather_preview(const Forecast& value, WeatherNotice notice);
