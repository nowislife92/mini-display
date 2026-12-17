#include "button_action.h"

int32_t button_action_clamp(int32_t value, int32_t fallback) {
    if (value >= BTN_ACT_BRIGHTNESS && value <= BTN_ACT_HIDE_OR_NIGHT) return value;
    if (value >= 0 && value <= 5) return BTN_ACT_NONE;
    // Invalidate previously saved shortcuts without treating a malformed
    // packet as a request to overwrite an existing preference.
    const int key = value & 255;
    if ((value & ~0x1fff) == 0x10000 && key >= 4 && key <= 0x73) return BTN_ACT_NONE;
    if (value > 0x20000 && value <= 0x203ff) return BTN_ACT_NONE;
    return fallback;
}
