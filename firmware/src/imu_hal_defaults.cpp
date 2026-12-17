// Defaults for the optional IMU and sound HAL functions a board may not
// implement: no taps, no tap log, never busy. A board's own definitions
// replace these (they're weak).
#include "hal/imu_hal.h"
#include "hal/sound_hal.h"

__attribute__((weak)) uint8_t imu_hal_take_taps(void) { return 0; }
__attribute__((weak)) void imu_hal_tap_log(bool) {}
__attribute__((weak)) void imu_hal_print(void) {}
__attribute__((weak)) bool sound_hal_busy(void) { return false; }

__attribute__((weak)) void imu_hal_sensitivity(uint8_t) {}
__attribute__((weak)) void imu_hal_picking(bool) {}
__attribute__((weak)) void imu_hal_trace(bool) {}
