#pragma once
#include <stdint.h>

// Optional accelerometer-driven orientation tracker. Returns 0..3 (quarter
// turns CW from default mounting). Boards without an IMU — or boards with
// rotation intentionally disabled, like AMOLED-1.8 fixed at 0° — return 0
// from imu_hal_rotation_quadrant() and no-op on init/tick.

void    imu_hal_init(void);
void    imu_hal_tick(void);
uint8_t imu_hal_rotation_quadrant(void);

// Taps on the casing since the last call (tap_detect.h; boards that can't
// tell report none). Called once per loop pass; the caller adds its own
// vetoes (touch, buttons, the board's own chime).
uint8_t imu_hal_take_taps(void);
// Print every jolt the tap detector decides, for tuning (serial `taps`).
void    imu_hal_tap_log(bool on);
// Print the accelerometer's state (serial `imu`).
void    imu_hal_print(void);

// Lower the threshold only during deliberate selection.
void imu_hal_sensitivity(uint8_t level);
void imu_hal_picking(bool open);
void imu_hal_trace(bool on);
