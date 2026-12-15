#pragma once
#include <stdint.h>

// User-controlled display brightness, persisted to NVS. The PWR button's
// short press cycles the levels via brightness_cycle(). Board v2 keeps two:
// the day screen's (NVS `brt_idx`, as before) and the night clock's
// (`brt_n`, extra dim); the one in use follows brightness_set_night().
// idle owns the actual panel brightness, so this routes the chosen level
// through idle_set_awake_brightness().
void    brightness_init(void);    // load saved levels from NVS and apply
void    brightness_cycle(void);   // advance the current mode's level, save, apply
uint8_t brightness_get(void);     // current PWM level (0..255)
uint8_t brightness_index(void);   // the current mode's level index (0..3)
void    brightness_set_night(bool on);          // which mode's level applies
bool    brightness_night(void);
// The app's levels (`br`): -1 leaves that mode's level alone.
void    brightness_set_levels(int8_t day, int8_t night);
