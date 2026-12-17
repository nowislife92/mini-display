#pragma once
#include <lvgl.h>

// A cheap refresh instrument for the `perf` serial command. While a window
// is open (the face rising, settling or dropping, Clawd performing on the meters), every LVGL
// refresh that sends pixels to the panel is counted: how long it took
// (render + flush, since the flush is synchronous), how much of that was the
// flush itself, how many pixels went out, and the longest gap between two
// such frames (the visible stutter). `perf` prints the last run of each.

// face-rise ends when the rising face first reaches rest; face-settle is the
// spring settle after it.
enum PerfWindow { PERF_FACE_RISE, PERF_FACE_SETTLE, PERF_FACE_DROP, PERF_PERFORM, PERF_ARRIVAL, PERF_CHAT, PERF_DETAIL, PERF_CLOCK, PERF_WINDOW_COUNT };

void perf_attach(lv_display_t* disp, uint32_t refr_period_ms);   // once, after the display exists
void perf_begin(PerfWindow w);          // closes any other open window first
void perf_end(PerfWindow w);            // no-op unless w is the open window
void perf_print(void);                  // the `perf` serial command
void perf_composite(uint32_t us); // one completed direct transfer, outside LVGL

// Breakdown of work between transfers on the main task. Microseconds.
enum PerfPhase { P_PREP, P_UI, P_RADIO, P_POWER, P_IMU, P_PRELUDE, P_EVENTS, P_PHASES };
void perf_phase(PerfPhase p, uint32_t since);
