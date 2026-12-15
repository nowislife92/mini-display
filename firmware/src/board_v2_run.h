#pragma once
// Board v2 on the device: takes the app's v2 writes (board_v2.h), runs the
// two new button actions, the tap that hides chats, the night clock and its
// brightness, and picks which screen shows (night > chats > v2 rows > v1
// cards > stock). main.cpp calls in; ui_v2.cpp draws.
#include <stdint.h>
#include "board_v2.h"

void v2_setup(void);                  // after ui_init and brightness_init
// A v2 write (kind from v2_classify, not W_NONE or W_LIST). Returns false
// when it didn't parse (main nacks it).
bool v2_on_write(WriteKind kind, const char* json);
// The account list changed (a new one, or it went).
void v2_list_changed(void);
void v2_link(bool connected);         // the BLE link came up or went
void v2_tick(void);                   // every loop pass
// The button presets. Return true when they did something.
void v2_desk_cycle(void);
void v2_hide_or_night(void);
// A tap on the casing (main.cpp, after its vetoes; serial `tap`): opens
// the Desk Status picker or moves it on (desk_picker.h).
void v2_tap(void);
// PWR's brightness: cycles the current mode's level (and says so on v2).
void v2_brightness(void);
// A chime is welcome now: not in the quiet hours, not under the night clock.
bool v2_sound_ok(void);
