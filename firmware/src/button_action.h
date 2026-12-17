#pragma once
#include <stdint.h>

// Wire values are stable. Removed keyboard and media actions map to Nothing.
enum ButtonPreset : int32_t {
    BTN_ACT_NONE = 0,
    BTN_ACT_BRIGHTNESS = 6,
    BTN_ACT_NEXT_ACCOUNT = 7,
    BTN_ACT_DESK_CYCLE = 8,
    BTN_ACT_HIDE_OR_NIGHT = 9,
};
constexpr auto BTN_ACT_PRIMARY_DEFAULT = BTN_ACT_NONE;
constexpr auto BTN_ACT_SECONDARY_DEFAULT = BTN_ACT_NONE;
constexpr auto BTN_ACT_PWR_DEFAULT = BTN_ACT_BRIGHTNESS;
int32_t button_action_clamp(int32_t value, int32_t fallback);
