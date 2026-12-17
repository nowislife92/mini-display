#pragma once
#include <stdint.h>
#include <math.h>

// Approximate light hours from the local calendar, never a location request.
// Use a temperate daylight curve; local noon is the midpoint year-round.
inline bool daylight_at(int day_of_year, int minute) {
    const int half = 360 + (int)lroundf(90.f * sinf(6.2831853f * (day_of_year - 80) / 365.25f));
    return minute >= 720-half && minute < 720+half;
}
struct AutoBrightness {
    uint8_t mode = 2; // 0 Mac, 1 daylight, 2 manual
    int mac = -1, override_level = -1, at_press = -1;
    bool day = true;
    void update(uint8_t next, int source, bool light) {
        if (mode != next || light != day || (at_press >= 0 && source >= 0 && abs(source-at_press)>2))
            override_level = -1;
        if (override_level>=0 && at_press<0 && source>=0) at_press=source;
        mode=next; mac=source; day=light;
    }
    void press(int step) { override_level = step; at_press = mac; }
    int resolve(int day_step, int night_step, bool clock) const {
        if (clock) return night_step;
        if (mode==2) return day_step;
        if (override_level>=0) return override_level;
        if (mode==0 && mac>=0) return mac;
        return day ? day_step : night_step;
    }
};
