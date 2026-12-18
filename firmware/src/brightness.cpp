#include "weather.h"
#include <time.h>
#include "auto_brightness.h"
#include "brightness.h"
#include "idle.h"
#include "night.h"
#include <Preferences.h>
#include <Arduino.h>

#include "wifi_link.h"

static BrightnessSettings levels;
static StableMonitorStep monitor;
static bool light = true, night_mode = false, dirty = false;
static uint32_t last_send, last_attempt;
static bool sent = false;

static void apply() { idle_set_awake_brightness(brightness_get()); }

static void commit() {
    Preferences p;
    last_attempt = millis();
    auto record = levels;
    record.held = monitor.stable;
    dirty = !p.begin("clawdmeter", false) || p.putBytes("brightness", &record, sizeof(record)) != sizeof(record);
    p.end();
    if (dirty) Serial.println("Brightness save failed, retrying");
}

void brightness_init() {
    Preferences p;
    if (p.begin("clawdmeter", true)) {
        if (p.getBytesLength("brightness") != sizeof(levels) ||
            p.getBytes("brightness", &levels, sizeof(levels)) != sizeof(levels) || !levels.valid()) {
            // Import 2.9.7 lazily. Do not touch flash on boot.
            levels = {};
            const auto d = p.getUChar("brt_d10", 8);
            const auto n = p.getUChar("brt_n10", 1);
            const auto mode = p.getUChar("light_mode", 2);
            if (d < BRIGHT_LEVELS) levels.held = levels.day = d;
            if (n < BRIGHT_LEVELS) levels.night = n;
            if (mode <= 2) levels.mode = mode;
        }
        p.end();
    }
    monitor.stable = levels.held;
    apply();
}

static void report_pending() {
    if (!levels.pending || dirty || !active_link()) return;
    char json[72];
    // -1 leaves the other setting alone, even when the Mac edited it offline.
    snprintf(json, sizeof(json), "{\"br\":{\"r\":%lu,\"d\":%d,\"n\":%d}}", (unsigned long)levels.revision,
             levels.pending & levels.DAY ? int(levels.day) : -1,
             levels.pending & levels.NIGHT ? int(levels.night) : -1);
    sent = link_send_json(json);
    last_send = millis();
}

void brightness_report_settings() {
    Serial.printf(R"({"mode":%u,"day":%u,"night":%u,"held":%u,"pending":%u,"unsaved":%d})" "\n",
                  levels.mode, levels.day, levels.night, levels.held, levels.pending, int(dirty));
}

void brightness_cycle() {
    levels.press(night_mode, light);
    commit();
    apply();
    report_pending();
}

uint8_t brightness_get() { return bright_level(night_mode, brightness_index()); }
uint8_t brightness_index() { return levels.resolve(night_mode, light); }
bool brightness_night() { return night_mode; }

void brightness_set_night(bool on) {
    if (on == night_mode) return;
    night_mode = on;
    apply();
}

bool brightness_receive(int d, int n, int mode, int mac, uint32_t ack) {
    if (levels.pending && !ack) report_pending();
    auto next = levels;
    next.receive(d, n, mode, mac, light, ack);
    const bool edited = next.day != levels.day || next.night != levels.night || next.mode != levels.mode ||
                        next.pending != levels.pending;
    if (next.held != levels.held) monitor.changed = millis();
    const auto old = brightness_index();
    levels = next;
    if (edited) commit();
    if (old != brightness_index()) apply();
    return !dirty;
}

void brightness_tick(int day, int minute) {
    if (levels.mode == 0 && monitor.ready(levels.held, millis())) {
        monitor.stable = levels.held;
        commit();
    } else if (dirty && millis() - last_attempt >= 5000) commit();
    if (!sent || millis() - last_send >= 2000) report_pending();
    const uint8_t old = brightness_index();
    const int solar = weather_sun(weather_reading(), time(nullptr));
    if (solar >= 0) light = solar != 0;
    else if (day >= 0) light = daylight_at(day, minute);
    if (old != brightness_index()) apply();
}
