#pragma once
#include <stdint.h>

enum class Startup { Home, Boot, Pair, Connect, Read };
inline Startup startup_screen(bool boot, bool linked, bool owned, bool data, bool overlay) {
    if (boot)
        return Startup::Boot;
    if (overlay)
        return Startup::Home;
    if (!linked)
        return !owned ? Startup::Pair : data ? Startup::Home : Startup::Connect;
    return data ? Startup::Home : Startup::Read;
}

// CSS cubic-bezier: find the parameter for elapsed x, then evaluate y.
// The fill's y control point intentionally exceeds 1.
inline float startup_ease(int elapsed, int duration, float x1, float y1, float x2, float y2) {
    if (elapsed <= 0)
        return 0;
    if (elapsed >= duration)
        return 1;
    auto curve = [](float t, float p, float q) {
        float u = 1 - t;
        return 3 * u * t * (u * p + t * q) + t * t * t;
    };
    float lo = 0, hi = 1;
    for (int i = 0; i < 12; ++i) {
        float mid = (lo + hi) * .5f;
        if (curve(mid, x1, x2) * duration < elapsed)
            lo = mid;
        else
            hi = mid;
    }
    return curve((lo + hi) * .5f, y1, y2);
}
