#pragma once
// The Desk Status picker that taps on the casing open (pure, native
// `test_desk_picker`). The first tap shows the confirmed status, changing
// nothing; each further tap moves on Here → Phone → Away → Here; five
// seconds after the last tap the picker closes, and only a choice that
// differs from the status it opened on is sent, once, as that state.
#include <stdint.h>

#define DESK_PICK_MS 5000UL

// The bar has two 3 px radii. Keep at least one pixel until time is up,
// clipping the circle to the remaining width for its last five pixels.
constexpr int desk_bar_pixels(uint32_t left) {
    return left >= DESK_PICK_MS ? 400 : int((left * 400 + DESK_PICK_MS - 1) / DESK_PICK_MS);
}
constexpr int desk_bar_inset(int row) {
    return row == 0 || row == 5 ? 2 : row == 1 || row == 4 ? 1 : 0;
}

enum DeskWord : int8_t { DESK_NONE = -1, DESK_HERE = 0, DESK_PHONE = 1, DESK_AWAY = 2 };

DeskWord desk_word_parse(const char* s);     // "here"/"phone"/"away", else DESK_NONE
const char* desk_word_name(DeskWord w);      // "here"…, "" for none

struct DeskPicker {
    bool     open;
    DeskWord original;    // the confirmed status it opened on
    DeskWord shown;       // the choice now
    uint32_t last_tap_ms;
};

enum class PickTap : uint8_t {
    REFUSED,   // no confirmed status to start from: nothing opens
    OPENED,    // first tap: shows `original`
    MOVED,     // a further tap: `shown` moved on
};

// A tap. `confirmed` is the board's confirmed status, DESK_NONE when it has
// none (unknown, pending, failed, or no link).
PickTap desk_pick_tap(DeskPicker* p, DeskWord confirmed, uint32_t now);

// Time passing. Returns the state to send once the picker closes on a
// change, DESK_NONE otherwise (still open, or closed with nothing to send).
// `confirmed` is checked again: with none now (the link or the status went),
// the picker closes without sending; a choice equal to it is not sent.
DeskWord desk_pick_tick(DeskPicker* p, DeskWord confirmed, uint32_t now);

// Close without sending (the link dropped).
void desk_pick_cancel(DeskPicker* p);

// What's left of the countdown, 0..DESK_PICK_MS (0 when closed).
uint32_t desk_pick_left(const DeskPicker* p, uint32_t now);

// The three 72 px rows share the same left edge as the labels.
bool desk_pick_touch(DeskPicker* p, int x, int y, uint32_t now);
