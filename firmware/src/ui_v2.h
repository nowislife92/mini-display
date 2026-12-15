#pragma once
// Board v2 screens (480x480; Layout.v2): the A1 header (soft clock or
// "N CHATS WAITING", the Desk Status pill), four glance rows per account, the
// waiting-chat cards with compact rows, short toasts, and the night clock.
// ui.cpp owns the screen and the stock meters; this file draws only the v2
// widgets and tells ui.cpp when they take over (ui_stock_cover).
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

// The account rows (NULL: none; the stock or v1 screen shows).
void ui_v2_rows(const AccountList* list);
// The waiting chats (NULL or n == 0: none). Takes over from the rows.
void ui_v2_chats(const ChatList* list);
// Desk Status: the pill (and the night clock's quiet signal).
void ui_v2_desk(const DeskState* d);
// The night clock: on with its time, or off (NULL or !on).
void ui_v2_night(const NightCmd* n);
bool ui_v2_night_on(void);

// A toast for TOAST_MS: a big word in `rgb` over a small dim line. level >= 0
// draws a four-step meter under the word instead of the line (brightness).
#define TOAST_MS 1500
void ui_v2_toast(const char* big, const char* small, uint32_t rgb, int level = -1);

// The Desk Status picker (casing taps): the whole screen in `state`'s
// colour with its word, and a bar along the bottom that shrinks with the
// time left (left_ms of total_ms). state NULL hides it.
void ui_v2_picker(const char* state, uint32_t left_ms, uint32_t total_ms);
bool ui_v2_picker_on(void);
// The picker's card in `state`'s colours for TOAST_MS, with `caption` over
// the word and no countdown: what a Desk Status button press shows.
void ui_v2_desk_flash(const char* state, const char* caption);

// A Claude Code question with no chat card for it: a banner over the header
// until it's cleared or tapped (NULL hides it). It goes when chat cards or
// the night clock show.
void ui_v2_alert(const char* message);
bool ui_v2_alert_on(void);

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

// Desk Status colours (pill fill, text).
uint32_t desk_rgb(const char* state);
