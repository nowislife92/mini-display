#pragma once
#include <stdint.h>
#include <string.h>

// A new press after the sheet appears is required. Repeated packets and
// continuing to hold the two keys must not extend or re-open the question.
struct FactoryGate {
    enum Result { None, Cancel, Erase };
    uint32_t start = 0, both_at = 0;
    bool shown = false, open = false, holding = false, fired = false, released = false;
    bool ask(uint32_t now, bool blocked, bool /*down*/) {
        if (open || blocked) return false;
        open = true;
        start = now;
        shown = released = false;
        return true;
    }
    bool chord(uint32_t now, bool left, bool right, bool blocked, bool down) {
        if (!left && !right) fired = false;
        if (!left || !right || blocked || open) { holding = false; return false; }
        if (!holding) { holding = true; both_at = now; }
        if (fired || now - both_at < 10000) return false;
        fired = true;
        return ask(now, false, down);
    }
    Result tick(uint32_t now, bool down, bool cancel) {
        if (!open) return None;
        if (cancel || now-start >= 30000) {open = false; return Cancel;}
        // Ignore presses already in progress during arrival, even if the
        // display took several frames to wake or redraw.
        if (!shown || now-start < 350) return None;
        if (!down) released = true;
        else if (released) {open = false; return Erase;}
        return None;
    }
    static bool matches(const char* actual, const char* requested) {
        return actual && requested && strlen(actual)==17 && !strcmp(actual, requested);
    }
};
