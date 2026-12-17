#pragma once
// Mini Display home tiles, chat and notice sheets, controls and clocks.
#include <lvgl.h>
#include "board_v2.h"
#include "multi_account.h"
#include "night.h"

struct Layout;

// Build the widgets: rows and cards inside `usage_group` (so the pairing hint
// and the stale dimming cover them), the header and pill on `scr`. Call once
// from ui_init, before the corner Clawd is created. Does nothing when the
// layout has no v2.
void ui_v2_build(lv_obj_t* scr, lv_obj_t* usage_group, const Layout& L);

// The overlays (night clock, toast) go on top of everything else on the
// screen: call once at the end of ui_init.
void ui_v2_build_overlays(lv_obj_t* scr);

// The account rows (NULL while waiting for the first reading).
void ui_v2_rows(const AccountList* list);
// The waiting chats (NULL or n == 0: none). Takes over from the rows.
void ui_v2_chats(const ChatList* list);
// Desk Status: the pill (and the night clock's quiet signal).
void ui_v2_desk(const DeskState* d);
// The night clock: on with its time, or off (NULL or !on).
void ui_v2_night(const NightCmd* n);
bool ui_v2_night_on(void);

// Static confirmations and the brightness card.
enum class ToggleIcon { None, Night, Sound, Knock, Clock, Face };
void ui_v2_toggle(ToggleIcon icon, const char* name, bool enabled);
void ui_v2_toast(const char* big, const char* small, int level = -1);

// The Desk Status picker (casing taps): the whole screen in `state`'s
// colour with its word, and a bar along the bottom that shrinks with the
// time left. A selection starts a new five-second countdown, null closes.
void ui_v2_picker(const char* state);
bool ui_v2_picker_on(void);
void ui_v2_desk_saved(const char* state);

// A standalone hook shares the full-screen chat layout. No synthetic
// episode ID is sent to Orca when a local notice is dismissed.
void ui_v2_question(const char* message);
bool ui_v2_dismiss_question();

// This panel draws board v2 (Layout.v2).
bool ui_v2_capable(void);

// Whether v2 widgets are on screen (rows or chats), and whether chats are.
bool ui_v2_showing(void);
bool ui_v2_chats_visible(void);
// The icon keys of the cards on screen (non-empty only); returns how many.
uint8_t ui_v2_visible_icons(const char* out[CHAT_MAX]);
// Repaint in the live palette (theme_palette.h).
void ui_v2_apply_theme(void);
// The episode ids of the chats on screen; returns how many.
uint8_t ui_v2_visible_ids(char out[CHAT_MAX][CHAT_ID_LEN + 1]);

// The icon store is about to reuse `key`'s slot: stop drawing it.
void ui_v2_icon_evicted(const char* key);
// An icon arrived: draw it on the cards that wait for it.
void ui_v2_icons_changed(void);

// Per-frame work: the clock's minute, the toast's timeout, the night
// clock's drift.
void ui_v2_tick(void);

void ui_v2_transport(int t);
void ui_v2_offline(bool on);
void ui_v2_joining(const char* ssid);
bool ui_v2_detail_tap(int x, int y);
void ui_v2_meter(bool used, int i, const char* name, const uint8_t* values, int n, int64_t reset);
void ui_v2_quota(int i, bool back);

void ui_v2_join_failed();

bool ui_v2_home_ready();
bool ui_v2_desk_ready();
bool ui_v2_desk_hit(int x, int y);
void ui_v2_trace(bool enabled);

bool ui_weather_tap(int x,int y);
bool ui_weather_alert(const char* title);
