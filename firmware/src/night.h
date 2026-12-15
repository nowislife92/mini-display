#pragma once
// The night clock: a calm, dim clock while the computer is locked (the app's
// `nc`), or by hand (the Right button). Pure rules, tested natively
// (test_board_v2); ui.cpp draws it and idle.cpp keeps the panel lit for it.
#include <stdint.h>

// on: the night clock shows. manual: the owner toggled it by hand, which
// holds until the computer next locks or unlocks. app_on/app_known: the
// app's last word, to tell a lock/unlock change from a repeat.
struct NightState {
    bool on;
    bool manual;
    bool app_on;
    bool app_known;
};

// The app says locked (true) or unlocked. A change (or the first word)
// overrides a manual toggle; a repeat (on connect, on wake) leaves a manual
// toggle alone.
NightState night_from_app(NightState s, bool app_on);

// The owner's toggle.
NightState night_toggle(NightState s);

// Whether the panel stays lit: the night clock overrides the pairing hint,
// the idle timeout and display sleep (link gone, quiet hours).
bool night_display_awake(bool night_on, bool sleep_rule_dark);

// Burn-in drift: an offset within ±NIGHT_DRIFT_PX on each axis that changes
// every NIGHT_DRIFT_MIN minutes.
#define NIGHT_DRIFT_PX 6
#define NIGHT_DRIFT_MIN 4
void night_drift(uint32_t minute, int16_t* dx, int16_t* dy);

// Local time from UTC seconds plus an offset: "8:24" + "PM" (fmt 12) or
// "20:24" + "" (fmt 24), and the date as "MON DEC 14".
void night_format(int64_t epoch_utc, int16_t utc_off_min, uint8_t fmt,
                  char hhmm[6], char ampm[3], char date[12]);

// Panel brightness for a step: one scale for day and night, readable at its
// dimmest, {10,16,24,36,52,72,100,140,190,255} (each mode keeps its own
// step). Out-of-range steps clamp to the last.
#define BRIGHT_LEVELS 10
uint8_t bright_level(bool night, uint8_t idx);
