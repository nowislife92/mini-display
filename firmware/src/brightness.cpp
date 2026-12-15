#include "brightness.h"
#include "idle.h"
#include "night.h"
#include <Preferences.h>
#include <Arduino.h>

// Four steps per mode (night.h bright_level): day {64,128,200,255}, default
// index 2 (200, the old hard-coded level); night {3,8,16,32}, default 0.
#define DAY_DEFAULT_IDX   2
#define NIGHT_DEFAULT_IDX 0

static uint8_t day_idx = DAY_DEFAULT_IDX;
static uint8_t night_idx = NIGHT_DEFAULT_IDX;
static bool    night_mode = false;

static void apply(void) {
    idle_set_awake_brightness(brightness_get());
}

static void save(const char* key, uint8_t idx) {
    Preferences prefs;
    prefs.begin("clawdmeter", false);
    prefs.putUChar(key, idx);
    prefs.end();
}

void brightness_init(void) {
    Preferences prefs;
    prefs.begin("clawdmeter", true);
    const uint8_t d = prefs.getUChar("brt_idx", 0xFF);
    const uint8_t n = prefs.getUChar("brt_n", 0xFF);
    prefs.end();
    if (d < BRIGHT_LEVELS) day_idx = d;
    if (n < BRIGHT_LEVELS) night_idx = n;
    apply();
    Serial.printf("Brightness init: level=%u (day idx=%u, night idx=%u)\n", brightness_get(), day_idx, night_idx);
}

void brightness_cycle(void) {
    if (night_mode) {
        night_idx = (night_idx + 1) % BRIGHT_LEVELS;
        save("brt_n", night_idx);
    } else {
        day_idx = (day_idx + 1) % BRIGHT_LEVELS;
        save("brt_idx", day_idx);
    }
    apply();
    Serial.printf("Brightness cycled: level=%u (%s idx=%u)\n", brightness_get(),
                  night_mode ? "night" : "day", brightness_index());
}

uint8_t brightness_get(void) { return bright_level(night_mode, brightness_index()); }
uint8_t brightness_index(void) { return night_mode ? night_idx : day_idx; }
bool brightness_night(void) { return night_mode; }

void brightness_set_night(bool on) {
    if (on == night_mode) return;
    night_mode = on;
    apply();
}

void brightness_set_levels(int8_t day, int8_t night) {
    if (day >= 0 && day < BRIGHT_LEVELS && (uint8_t)day != day_idx) {
        day_idx = (uint8_t)day;
        save("brt_idx", day_idx);
    }
    if (night >= 0 && night < BRIGHT_LEVELS && (uint8_t)night != night_idx) {
        night_idx = (uint8_t)night;
        save("brt_n", night_idx);
    }
    apply();
}
