#include "memory_stats.h"
#ifdef ARDUINO_ARCH_ESP32
#include <Arduino.h>
#include <atomic>
#include <esp_heap_caps.h>
#include <freertos/FreeRTOS.h>
#include <freertos/task.h>

namespace {
constexpr uint32_t INTERNAL_CAPS = MALLOC_CAP_8BIT | MALLOC_CAP_INTERNAL;
constexpr uint32_t EXTERNAL_CAPS = MALLOC_CAP_8BIT | MALLOC_CAP_SPIRAM;
std::atomic<unsigned> failures{};
void failed(size_t, uint32_t, const char*) { failures.fetch_add(1, std::memory_order_relaxed); }
struct Stats {
    unsigned free, largest, low, psram, errors;
};
Stats sample() {
    return {unsigned(heap_caps_get_free_size(INTERNAL_CAPS)), unsigned(heap_caps_get_largest_free_block(INTERNAL_CAPS)),
            unsigned(heap_caps_get_minimum_free_size(INTERNAL_CAPS)), unsigned(heap_caps_get_free_size(EXTERNAL_CAPS)),
            failures.load(std::memory_order_relaxed)};
}
// Capture the names while the scheduler still owns the task handles. Do
// not keep a TaskStatus_t (it includes a borrowed name) between samples.
constexpr unsigned MAX_TASKS = 40;
struct Tasks {
    TaskStatus_t v[MAX_TASKS];
    char names[MAX_TASKS][configMAX_TASK_NAME_LEN];
    char compact[290];
    uint32_t at;
    unsigned n;
};
// Serial may attach after boot. Keep the six setup checkpoints so a
// later mem command can still account for the allocations made by each.
struct Checkpoint { const char* name; Stats stats; };
Checkpoint boot[7];
unsigned stages;
Tasks* tasks;
void refresh(bool force) {
    if (!tasks || (!force && tasks->n && uint32_t(millis() - tasks->at) < 15000))
        return;
    vTaskSuspendAll();
    tasks->n = uxTaskGetSystemState(tasks->v, MAX_TASKS, nullptr);
    for (unsigned i = 0; i < tasks->n; i++)
        strlcpy(tasks->names[i], tasks->v[i].pcTaskName, configMAX_TASK_NAME_LEN);
    xTaskResumeAll();
    size_t used = 0;
    tasks->compact[0] = 0;
    for (unsigned i = 0; i < tasks->n; i++) {
        char pair[40];
        auto& t = tasks->v[i];
        int n = snprintf(pair, sizeof(pair), "%s[%u,%u]", i ? "," : "", unsigned(t.xTaskNumber),
                         unsigned(t.usStackHighWaterMark));
        if (n <= 0 || used + size_t(n) >= sizeof(tasks->compact))
            break;
        memcpy(tasks->compact + used, pair, n + 1);
        used += n;
    }
    tasks->at = millis();
}
} // namespace
void memory_stage(const char* name) {
    const auto m = sample();
    if (stages < 7 && strcmp(name, "live") && strcmp(name, "TLS")) boot[stages++] = {name, m};
    Serial.printf("RAM %s: free=%u largest=%u minimum=%u psram=%u failed=%u\n", name, m.free, m.largest, m.low,
                  m.psram, m.errors);
}
void memory_begin() {
    tasks = static_cast<Tasks*>(heap_caps_calloc(1, sizeof(Tasks), EXTERNAL_CAPS));
    heap_caps_register_failed_alloc_callback(failed);
    memory_stage("start");
}
void memory_fields(char* dest, size_t capacity) {
    refresh(false);
    auto m = sample();
    const int n = snprintf(dest, capacity, "\"mem\":[%u,%u,%u,%u,%u],\"stack\":[%s]", m.free, m.largest, m.low,
                           m.psram, m.errors, tasks ? tasks->compact : "");
    if (n < 0 || size_t(n) >= capacity)
        snprintf(dest, capacity, "\"mem\":[%u,%u,%u,%u,%u]", m.free, m.largest, m.low, m.psram, m.errors);
}
void memory_report() {
    refresh(true);
    for (unsigned i = 0; i < stages; i++) {
        const auto& b = boot[i];
        Serial.printf("RAM boot-%s: free=%u largest=%u minimum=%u psram=%u failed=%u\n", b.name, b.stats.free,
                      b.stats.largest, b.stats.low, b.stats.psram, b.stats.errors);
    }
    memory_stage("live");
    if (tasks)
        for (unsigned i = 0; i < tasks->n; i++)
            Serial.printf("stack %u %s %u\n", unsigned(tasks->v[i].xTaskNumber), tasks->names[i],
                          unsigned(tasks->v[i].usStackHighWaterMark));
}
#else
void memory_begin() {}
void memory_report() {}
void memory_fields(char* dest, size_t capacity) {
    if (capacity)
        *dest = 0;
}
void memory_stage(const char*) {}
#endif
