#pragma once
// Board v2 on the device: takes the app's v2 writes (board_v2.h), runs the
// two new button actions, the tap that hides chats, the night clock and its
// brightness, and selects the live account or chat data. Mini Display
// owns startup, including the time before the first reading arrives.
#include <stdint.h>
#include "board_v2.h"

const ClockPreferences& v2_clock_prefs();
void v2_report_settings();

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
bool v2_knocks_enabled(void);
void v2_tap(void);
// PWR's brightness: cycles the current mode's level (and says so on v2).
void v2_brightness(void);
// A chime is welcome now: not in the quiet hours, not under the night clock.
bool v2_sound_ok(void);

struct UsageData;
void v2_usage(const UsageData& u);
void v2_received();

void v2_chime(unsigned event);

void v2_block_input(bool on);
void v2_preview(const char* mode);
void usb_reattach();  // main.cpp: let go of USB for half a second, like a pulled cable.
void v2_forget();  // Drop the previous owner’s snapshot and clock state.

void v2_press_point(int x,int y);
