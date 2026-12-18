#pragma once
#include <stdint.h>

// Brightness and unacknowledged board changes live together in NVS.
void brightness_report_settings();
void    brightness_init(void);    // load saved levels from NVS and apply
void    brightness_cycle(void);   // advance the current mode's level, save, apply
uint8_t brightness_get(void);     // current PWM level (0..255)
uint8_t brightness_index(void);   // the current mode's step (0..9)
void    brightness_set_night(bool on);          // which mode's level applies
bool    brightness_night(void);
bool brightness_receive(int day, int night, int mode, int mac, uint32_t ack);
void brightness_tick(int day, int minute);
