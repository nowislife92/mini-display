#include "weather.h"
#include <ArduinoJson.h>
#include <math.h>

bool weather_local(int64_t at, int64_t now, int64_t header_wall, struct tm& result) {
    if (at <= 0)
        return false;
    const time_t utc = at, current = now;
    struct tm zone_now{}, header{};
    // Apply the saved POSIX zone separately for each forecast hour, including
    // a DST transition. If the Mac has moved, prefer its latest clock offset.
    if (header_wall > 0 && localtime_r(&current, &zone_now)) {
        const time_t local = header_wall;
        if (!gmtime_r(&local, &header))
            return false;
        if (header.tm_hour != zone_now.tm_hour || header.tm_min != zone_now.tm_min ||
            header.tm_yday != zone_now.tm_yday) {
            const int64_t delta = header_wall - now;
            const time_t shifted = at + ((delta + (delta < 0 ? -30 : 30)) / 60) * 60;
            return gmtime_r(&shifted, &result) != nullptr;
        }
    }
    return localtime_r(&utc, &result) != nullptr;
}
bool weather_options(const int32_t* data, size_t n, WeatherOptions& result) {
    if (!n) {
        result = {};
        return true;
    }
    if (n != 5 || !data || data[0] < -9000 || data[0] > 9000 || data[1] < -18000 || data[1] > 18000)
        return false;
    for (int i = 2; i < 5; ++i)
        if (data[i] != 0 && data[i] != 1)
            return false;
    result = {int16_t(data[0]), int16_t(data[1]), 1, uint8_t(data[2]), uint8_t(data[3]), uint8_t(data[4])};
    return true;
}

static bool temperature(JsonVariantConst v, int16_t& tenths) {
    if (!v.is<float>())
        return false;
    const float c = v.as<float>();
    if (!isfinite(c) || c < -100 || c > 80)
        return false;
    tenths = int16_t(lroundf(10 * c));
    return true;
}
bool weather_decode(const char* json, Forecast& result) {
    JsonDocument parsed;
    if (!json || deserializeJson(parsed, json))
        return false;
    const auto c = parsed["current"].as<JsonObjectConst>();
    const auto d = parsed["daily"].as<JsonObjectConst>();
    const auto h = parsed["hourly"].as<JsonObjectConst>();
    const auto m = parsed["minutely_15"].as<JsonObjectConst>();
    Forecast f{};
    f.at = c["time"].as<int64_t>();
    if (f.at < 1700000000 || !temperature(c["temperature_2m"], f.now) || !c["weather_code"].is<uint8_t>() ||
        !c["precipitation"].is<float>() || !c["is_day"].is<int>())
        return false;
    f.code = c["weather_code"];
    f.day = c["is_day"].as<int>() != 0;
    f.dry = c["precipitation"].as<float>() == 0;
    if (!temperature(d["temperature_2m_max"][0], f.high) || !temperature(d["temperature_2m_min"][0], f.low) ||
        !temperature(d["temperature_2m_min"][1], f.tonight))
        return false;
    f.sunrise = d["sunrise"][0].as<int64_t>();
    f.sunset = d["sunset"][0].as<int64_t>();
    f.tomorrow = d["time"][1].as<int64_t>();
    if (f.tomorrow <= f.at || f.tomorrow - f.at > 90000)
        return false;
    int next = 0;
    for (size_t i = 0; i < h["time"].size() && next < 12; i++) {
        auto& v = f.hours[next];
        v.at = h["time"][i].as<int64_t>();
        if (v.at <= f.at)
            continue;
        if (!temperature(h["temperature_2m"][i], v.tenths) || !h["weather_code"][i].is<uint8_t>() ||
            !h["precipitation_probability"][i].is<uint8_t>())
            return false;
        v.code = h["weather_code"][i];
        v.chance = h["precipitation_probability"][i];
        if (v.chance > 100 || (next && v.at <= f.hours[next - 1].at))
            return false;
        ++next;
    }
    if (next != 12)
        return false;
    // Tomorrow's daily minimum can actually be tomorrow evening. Find
    // the minimum from this sunset to the next sunrise for the night notice.
    const int64_t dawn = d["sunrise"][1].as<int64_t>();
    if (f.sunset > 0 && dawn > f.sunset && h["time"].size() > 0 &&
        h["time"][h["time"].size() - 1].as<int64_t>() >= dawn) {
        for (size_t i = 0; i < h["time"].size(); ++i) {
            const auto at = h["time"][i].as<int64_t>();
            int16_t amount;
            if (at < f.at || at < f.sunset || at > dawn || !temperature(h["temperature_2m"][i], amount))
                continue;
            if (!f.low_at || amount < f.tonight) {
                f.low_at = at;
                f.tonight = amount;
            }
        }
    }
    f.rain_in = -1;
    for (size_t i = 0; i < m["time"].size(); ++i) {
        const auto at = m["time"][i].as<int64_t>();
        if (at <= f.at || at - f.at > 1800 || !m["rain"][i].is<float>() || m["rain"][i].as<float>() <= 0)
            continue;
        // Hourly probability covers the hour ending at that timestamp.
        for (const auto& hour : f.hours)
            if (hour.at >= at) {
                if (hour.chance >= 70) {
                    f.rain_in = int((at - f.at) / 60);
                    f.rain_chance = hour.chance;
                    for (size_t k = i; k < m["time"].size(); ++k) {
                        if (!m["rain"][k].is<float>())
                            break;
                        if (m["rain"][k].as<float>() <= 0) {
                            f.rain_until = m["time"][k].as<int64_t>();
                            break;
                        }
                    }
                }
                break;
            }
        if (f.rain_in > 0)
            break;
    }
    result = f;
    return true;
}
WeatherNotice WeatherAlerts::check(const Forecast& f, int64_t now, int local_hour) {
    const int age = weather_age(f, now);
    if (age < 0 || age >= 45)
        return WeatherNotice::None;
    if (!f.dry || f.rain_in >= 0)
        dry_since = 0;
    else if (!dry_since)
        dry_since = now;
    else if (now - dry_since >= 3600)
        rain_spell = false;
    if (f.dry && f.rain_in > age && f.rain_in - age <= 30 && !rain_spell) {
        rain_spell = true;
        return WeatherNotice::Rain;
    }
    if (local_hour == 18 && f.tomorrow > now && f.tonight <= 0 && last_freeze != f.tomorrow) {
        last_freeze = f.tomorrow;
        return WeatherNotice::Freeze;
    }
    return WeatherNotice::None;
}
