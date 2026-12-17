#include "board.h"
#include <Arduino.h>
#include <Wire.h>

// Bring up the shared I2C bus. AMOLED-2.16 has no IO expander, so this is
// all the early init needed before display/touch/power/imu HAL calls.
extern "C" void board_init(void) {
    // SensorLib reads up to 240 bytes from the accelerometer FIFO.
    // At 448 Hz a 50 ms frame already exceeds Wire's default 128 bytes.
    Wire.setBufferSize(256);
    Wire.begin(IIC_SDA, IIC_SCL, 400000);
}

#include "../../hal/display_hal.h"

// The main task owns the job and joins each one before starting the next.
static void (*job)();
static SemaphoreHandle_t finished;
static TaskHandle_t reader;
static void run_job(void*) {
    for (;;) {
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
        job();
        xSemaphoreGive(finished);
    }
}
bool board_parallel(void (*work)()) {
    if (job) return false;
    if (!reader) {
        finished = xSemaphoreCreateBinary();
        if (!finished) return false;
        if (xTaskCreatePinnedToCore(run_job, "motion", 2560, nullptr, 2, &reader, 0) != pdPASS) {
            vSemaphoreDelete(finished);
            reader = nullptr;
            return false;
        }
    }
    job = work;
    xTaskNotifyGive(reader);
    return true;
}
void board_join() {
    xSemaphoreTake(finished, portMAX_DELAY);
    job = nullptr;
}
