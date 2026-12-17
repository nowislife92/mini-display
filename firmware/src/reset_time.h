#pragma once

// Legacy reset modes are accepted in saved settings and the shared payload.
// Mini Display formats tile countdowns and detail clocks in ui_v2.cpp.
enum ResetTimeMode {
    RESET_TIME_COUNTDOWN = 0,
    RESET_TIME_TIME      = 1,
    RESET_TIME_BOTH      = 2,
};

inline ResetTimeMode reset_time_mode_clamp(int v) {
    return v == RESET_TIME_TIME || v == RESET_TIME_BOTH ? (ResetTimeMode)v : RESET_TIME_COUNTDOWN;
}
