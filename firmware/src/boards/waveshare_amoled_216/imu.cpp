#include "../../hal/imu_hal.h"
#include "board.h"
#include <Arduino.h>
#include <Wire.h>
#include <ImuDrv.hpp>
#include "../../tap_detect.h"

// Poll and hysteresis timing
#define IMU_POLL_MS       100    // ~10 Hz
#define STABLE_TIME_MS    300    // orientation must hold this long before rotating
#define TILT_THRESHOLD    0.5f   // ~30° from axis (sin 30° ≈ 0.5)

static SensorQMI8658 imu;
static uint8_t  current_rotation   = 0;
static uint8_t  candidate_rotation = 0;
static uint32_t candidate_since    = 0;
static uint32_t last_poll_ms       = 0;
static bool     imu_ok             = false;
static float    accel_scale        = 0;      // g per LSB, set by configAccel()

// Taps on the casing: the accelerometer runs fast with no low-pass filter
// and streams into its FIFO, which every tick drains into the tap detector
// (a tap is over in a few milliseconds; the old 10 Hz poll can't see one).
// If the FIFO can't be set up, it falls back to the slow poll, no taps.
#define TAP_ODR_HZ        448.0f
#define FIFO_READ_MS      20       // ~9 samples a read
#define FIFO_MAX          128
static bool          fifo_ok   = false;
static TapDetector   taps;
static uint8_t       tap_count = 0;
static bool          tap_log   = false;
static bool          trace_samples;
static uint32_t      last_fifo_ms = 0;
static AccelerometerData* fifo_buf;
static float         last_fifo[3] = {0, 0, 0};   // the newest FIFO sample, g (serial `imu`)
// `taps on`: the biggest jolt and change each quarter second, for tuning.
static float         meter_m = 0, meter_jerk = 0;
static uint32_t      meter_at = 0;
static uint16_t      meter_n = 0;

static uint8_t accel_to_rotation(float ax, float ay) {
    float abs_ax = fabsf(ax);
    float abs_ay = fabsf(ay);
    if (abs_ax < TILT_THRESHOLD && abs_ay < TILT_THRESHOLD) {
        return 255;  // ambiguous (face-up/down)
    }
    if (abs_ay > abs_ax) return (ay > 0) ? 3 : 1;
    return (ax > 0) ? 0 : 2;
}

// SensorLib 0.5's begin() also fails when the QMI8658's USID handshake
// times out, which 0.2.6 ignored; a failed begin() clears its own state,
// so a short bounded retry is safe.
#define IMU_BEGIN_TRIES   3

void imu_hal_init(void) {
    if (!fifo_buf)
        fifo_buf = static_cast<AccelerometerData*>(ps_calloc(FIFO_MAX, sizeof(AccelerometerData)));
    if (!fifo_buf) return;
    bool found = false;
    for (int i = 0; i < IMU_BEGIN_TRIES && !found; i++) {
        if (i) delay(10);
        // No pins: board_init() already started Wire, and SensorLib would
        // call Wire.setPins() on the running bus (an [E] log line).
        found = imu.begin(Wire, QMI8658_L_SLAVE_ADDRESS);
    }
    if (!found) {
        Serial.println("QMI8658 init failed");
        return;
    }
    // Fast and unfiltered into a streaming FIFO, for taps; 8 g so a sharp
    // knock doesn't clip.
    fifo_ok = imu.configAccel(AccelFullScaleRange::FS_8G, TAP_ODR_HZ,
                              SensorQMI8658::LpfMode::OFF) &&
              imu.configFifo(SensorQMI8658::FifoMode::STREAM,
                             SensorQMI8658::FifoSamples::SAMPLES_128, 64) &&
              imu.enableAccel();
    if (!fifo_ok) {
        // SensorLib 0.5 has no low-power ODR for plain reads; 28 Hz is the
        // lowest normal-mode rate, still well above the 10 Hz poll.
        imu.configFifo(SensorQMI8658::FifoMode::BYPASS);
        if (!imu.configAccel(AccelFullScaleRange::FS_4G, 28.0f,
                             SensorQMI8658::LpfMode::MODE_3) ||
            !imu.enableAccel()) {
            Serial.println("QMI8658 accel config failed");
            return;
        }
    }
    tap_init(&taps, TAP_ODR_HZ, tap_tuning_default());
    accel_scale = imu.getAccelScale();
    imu_ok = true;
    Serial.printf("QMI8658 init OK (%s)\n", fifo_ok ? "taps on" : "no taps");
}

// Every FIFO sample through the tap detector; the newest one, in g, out.
static bool drain_fifo(float* ax, float* ay) {
    const uint16_t n = imu.readFromFifo(fifo_buf, FIFO_MAX, nullptr, 0);
    for (uint16_t i = 0; i < n; i++) {
        const float x = fifo_buf[i].raw.x * accel_scale;
        const float y = fifo_buf[i].raw.y * accel_scale;
        const float z = fifo_buf[i].raw.z * accel_scale;
        // Diagnostic mode only. Never block sensor service on a slow host.
        if (trace_samples && Serial.availableForWrite() >= 48)
            Serial.printf("xyz %lu %d %d %d\n", (unsigned long)taps.n, (int)lroundf(x*1000),
                          (int)lroundf(y*1000), (int)lroundf(z*1000));
        TapJolt ev;
        ev.why = nullptr;
        if (tap_feed(&taps, x, y, z, &ev) && tap_count < 255) tap_count++;
        if (taps.m > meter_m) meter_m = taps.m;
        if (taps.jerk_now > meter_jerk) meter_jerk = taps.jerk_now;
        meter_n++;
        if (tap_log && ev.why)
            Serial.printf("[tap] %s peak %.2fg bg %.3fg width %ums sharp %.2f\n", ev.why, ev.peak_g, ev.bg_g, ev.width_ms, ev.sharp);
    }
    if (tap_log && millis() - meter_at >= 250) {
        meter_at = millis();
        Serial.printf("[tap] level max %.3fg jerk %.3fg bg %.4fg (%u samples)\n", meter_m, meter_jerk, taps.bg, meter_n);
        meter_m = meter_jerk = 0;
        meter_n = 0;
    }
    if (!n) return false;
    last_fifo[0] = fifo_buf[n - 1].raw.x * accel_scale;
    last_fifo[1] = fifo_buf[n - 1].raw.y * accel_scale;
    last_fifo[2] = fifo_buf[n - 1].raw.z * accel_scale;
    *ax = fifo_buf[n - 1].raw.x * accel_scale;
    *ay = fifo_buf[n - 1].raw.y * accel_scale;
    return true;
}

void imu_hal_tick(void) {
    if (!imu_ok) return;
    uint32_t now = millis();
    float ax = 0, ay = 0;
    if (fifo_ok) {
        if (now - last_fifo_ms < FIFO_READ_MS) return;
        last_fifo_ms = now;
        const bool have = drain_fifo(&ax, &ay);
        if (!have || now - last_poll_ms < IMU_POLL_MS) return;
        last_poll_ms = now;
    } else {
        if (now - last_poll_ms < IMU_POLL_MS) return;
        last_poll_ms = now;
        int16_t rx, ry, rz;
        if (!imu.readAccelRaw(rx, ry, rz)) return;
        ax = rx * accel_scale;  // g
        ay = ry * accel_scale;
    }

    uint8_t target = accel_to_rotation(ax, ay);
    if (target == 255 || target == current_rotation) {
        candidate_rotation = current_rotation;
        return;
    }
    if (target != candidate_rotation) {
        candidate_rotation = target;
        candidate_since = now;
    } else if (now - candidate_since >= STABLE_TIME_MS) {
        current_rotation = target;
        Serial.printf("Rotation: %d\n", current_rotation);
    }
}

uint8_t imu_hal_rotation_quadrant(void) { return current_rotation; }

uint8_t imu_hal_take_taps(void) {
    const uint8_t n = tap_count;
    tap_count = 0;
    return n;
}

void imu_hal_sensitivity(uint8_t level) { tap_sensitivity(&taps, level); }
void imu_hal_picking(bool open) { taps.picking = open; }
void imu_hal_trace(bool on) { trace_samples = on; }
void imu_hal_tap_log(bool on) {
    meter_n = 0;
    meter_m = meter_jerk = 0;
    meter_at = millis();
    tap_log = on;
}

void imu_hal_print(void) {
    int16_t rx = 0, ry = 0, rz = 0;
    const bool direct = imu_ok && imu.readAccelRaw(rx, ry, rz);
    Serial.printf("imu: %s, fifo %.2f %.2f %.2f g, direct %s %.2f %.2f %.2f g, rotation %u\n",
                  fifo_ok ? "taps on" : (imu_ok ? "no taps" : "absent"), last_fifo[0], last_fifo[1], last_fifo[2],
                  direct ? "ok" : "failed", rx * accel_scale, ry * accel_scale, rz * accel_scale, current_rotation);
}
