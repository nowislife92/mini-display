#include "weather.h"
#include <time.h>
#include "auto_brightness.h"
#include "brightness.h"
#include "idle.h"
#include "night.h"
#include <Preferences.h>
#include <Arduino.h>

// One scale of ten steps for both modes (night.h bright_level), each mode
// with its own step: day defaults to 190, night to 16. The steps live under
// their own NVS keys (`brt_d10`, `brt_n10`): older scales' indexes would mean
// other levels on this one.
#define DAY_DEFAULT_IDX   8
#define NIGHT_DEFAULT_IDX 1
#define KEY_DAY   "brt_d10"
#define KEY_NIGHT "brt_n10"

static uint8_t day_idx = DAY_DEFAULT_IDX;
static uint8_t night_idx = NIGHT_DEFAULT_IDX;
static AutoBrightness automatic;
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
    const uint8_t d = prefs.getUChar(KEY_DAY, 0xFF);
    const uint8_t n = prefs.getUChar(KEY_NIGHT, 0xFF);
    const uint8_t source = prefs.getUChar("light_mode", 2);
    if (source<=2) automatic.mode=source;
    prefs.end();
    if (d < BRIGHT_LEVELS) day_idx = d;
    if (n < BRIGHT_LEVELS) night_idx = n;
    apply();
    Serial.printf("Brightness init: level=%u (day idx=%u, night idx=%u)\n", brightness_get(), day_idx, night_idx);
}

void brightness_cycle(void) {
    if (night_mode) {
        night_idx = (night_idx + 1) % BRIGHT_LEVELS;
        save(KEY_NIGHT, night_idx);
    } else {
        if (automatic.mode!=2) {
            automatic.press((brightness_index()+1)%BRIGHT_LEVELS);
            apply();
            return;
        }
        day_idx = (day_idx + 1) % BRIGHT_LEVELS;
        save(KEY_DAY, day_idx);
    }
    apply();
    Serial.printf("Brightness cycled: level=%u (%s idx=%u)\n", brightness_get(),
                  night_mode ? "night" : "day", brightness_index());
}

uint8_t brightness_get(void) { return bright_level(night_mode, brightness_index()); }
uint8_t brightness_index(void) { return automatic.resolve(day_idx,night_idx,night_mode); }
bool brightness_night(void) { return night_mode; }

void brightness_set_night(bool on) {
    if (on == night_mode) return;
    night_mode = on;
    apply();
}

static int source_step = -1;
void brightness_source(uint8_t mode, int mac) {
    if (automatic.mode != mode) save("light_mode", mode);
    source_step=mac;
    automatic.update(mode,mac,automatic.day);
    apply();
}
void brightness_tick(bool online,int day,int minute) {
    const uint8_t old = brightness_index();
    const int solar = weather_sun(weather_reading(), time(nullptr));
    const bool light = solar >= 0 ? solar != 0 : (day < 0 ? automatic.day : daylight_at(day, minute));
    automatic.update(automatic.mode, online ? source_step : -1, light);
    if (old!=brightness_index()) apply();
}
bool brightness_override() { return !night_mode && automatic.mode != 2; }

void brightness_set_levels(int8_t day, int8_t night) {
    if (day >= 0 && day < BRIGHT_LEVELS && (uint8_t)day != day_idx) {
        day_idx = (uint8_t)day;
        save(KEY_DAY, day_idx);
    }
    if (night >= 0 && night < BRIGHT_LEVELS && (uint8_t)night != night_idx) {
        night_idx = (uint8_t)night;
        save(KEY_NIGHT, night_idx);
    }
    apply();
}
