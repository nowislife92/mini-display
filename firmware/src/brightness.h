#pragma once
#include <stdint.h>

// User-controlled display brightness, persisted to NVS. The PWR button's
// short press cycles the steps via brightness_cycle(). One scale of ten
// steps; board v2 keeps a step per mode, the day screen's (NVS `brt_d10`) and
// the night clock's (`brt_n10`); the one in use follows brightness_set_night().
// idle owns the actual panel brightness, so this routes the chosen level
// through idle_set_awake_brightness().
void    brightness_init(void);    // load saved levels from NVS and apply
void    brightness_cycle(void);   // advance the current mode's level, save, apply
uint8_t brightness_get(void);     // current PWM level (0..255)
uint8_t brightness_index(void);   // the current mode's step (0..9)
void    brightness_set_night(bool on);          // which mode's level applies
bool    brightness_night(void);
// The app's levels (`br`): -1 leaves that mode's level alone.
void    brightness_set_levels(int8_t day, int8_t night);

void brightness_source(uint8_t mode, int mac);
void brightness_tick(bool online,int day,int minute);
bool brightness_override();
