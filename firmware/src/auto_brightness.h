#pragma once
#include <stdint.h>
#include <math.h>

// Approximate light hours from the local calendar, never a location request.
// Use a temperate daylight curve; local noon is the midpoint year-round.
inline bool daylight_at(int day_of_year, int minute) {
    const int half = 360 + (int)lroundf(90.f * sinf(6.2831853f * (day_of_year - 80) / 365.25f));
    return minute >= 720-half && minute < 720+half;
}
// One NVS record. A power loss cannot separate a local edit from its
// outstanding revision. Day includes its source, night is independent.
struct BrightnessSettings {
    uint32_t revision = 0;
    uint8_t day = 8, night = 1, mode = 2, held = 8;
    uint8_t pending = 0;
    static constexpr uint8_t DAY = 1, NIGHT = 2;

    bool valid() const {
        return day < 10 && night < 10 && held < 10 && mode <= 2 &&
               pending <= 3 && (!pending || revision);
    }
    int resolve(bool clock, bool light) const {
        if (clock) return night;
        if (mode == 0) return held;
        return mode == 1 && !light ? night : day;
    }
    void press(bool clock, bool light) {
        uint8_t step = (resolve(clock, light) + 1) % 10;
        if (clock) {
            night = step;
            pending |= NIGHT;
        } else {
            day = step;
            mode = 2;
            pending |= DAY;
        }
        if (++revision == 0) ++revision;
    }
    void receive(int d, int n, int source, int mac, bool light, uint32_t ack) {
        // A matching receipt proves durability. Its values may already
        // include a later edit in the Mac window.
        if (ack && ack == revision) pending = 0;
        if (!(pending & DAY)) {
            if (source == 0) {
                if (mac >= 0 && mac < 10) held = mac;
                else if (mode != 0) held = resolve(false, light);
            }
            mode = source;
            if (d >= 0) day = d;
        }
        if (!(pending & NIGHT) && n >= 0) night = n;
    }
};

// Persist a matched reading only after it stops moving. The stable value
// also goes into any immediate button/receipt write during those 60 s.
struct StableMonitorStep {
    uint8_t stable = 8;
    uint32_t changed = 0;
    bool ready(uint8_t current, uint32_t now) const {
        return stable != current && uint32_t(now - changed) >= 60000;
    }
};
