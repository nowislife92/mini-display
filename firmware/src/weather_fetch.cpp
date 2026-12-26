// Network work never runs on the LVGL thread. Only complete, validated
// forecasts for the current location cross the task boundary.
#include "weather.h"
#include "memory_stats.h"
#include "wifi_link.h"
#include <Arduino.h>
#include <time.h>
#include <string.h>
static Forecast current{};
static WeatherOptions options{};
// Unix time of the last completed fetch. -1 means the last attempt failed.
static int64_t status_at;
int64_t weather_status() { return status_at; }
static WeatherDelivery queued;
const Forecast& weather_reading() { return current; }
const WeatherOptions& weather_settings() { return options; }
WeatherDelivery& weather_delivery() { return queued; }
#ifdef MINI_WIFI
int64_t weather_now() { return time(nullptr); }
#include <freertos/idf_additions.h>
#include <new>
#include <WiFi.h>
#include <Preferences.h>
#include <esp_http_client.h>
#include <esp_crt_bundle.h>
#include <esp_heap_caps.h>
#include <atomic>
#include <mbedtls/platform.h>
// The prebuilt Arduino SDK pins each 16 KiB TLS record to internal RAM.
// Change only mbedTLS's allocation hooks, once, before BLE and Wi-Fi start.
static void* tls_alloc(size_t n, size_t size) {
    return heap_caps_calloc(n, size, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}
void weather_tls_setup() {
    if (psramFound() && mbedtls_platform_set_calloc_free(tls_alloc, heap_caps_free) == 0)
        Serial.println("Weather: TLS buffers in PSRAM, certificate bundle enabled");
}
static WeatherAlerts alerts;
static uint32_t due, retry = 60000;
static unsigned generation;
struct Job {
    Forecast result{};
    WeatherOptions where{};
    unsigned token = 0;
    bool success = false, overflow = false;
    size_t length = 0;
    char body[8192];
};
static std::atomic<bool> complete;
static Job* in_flight;
bool weather_fetching() { return in_flight != nullptr; }
static esp_err_t receive(esp_http_client_event_t* e) {
    if (e->event_id != HTTP_EVENT_ON_DATA)
        return ESP_OK;
    auto& j = *static_cast<Job*>(e->user_data);
    if (j.overflow || e->data_len < 0 || j.length + size_t(e->data_len) >= sizeof(j.body)) {
        j.overflow = true;
        return ESP_FAIL;
    }
    memcpy(j.body + j.length, e->data, e->data_len);
    j.length += e->data_len;
    return ESP_OK;
}
static void fetch(void* arg) {
    Job& j = *static_cast<Job*>(arg);
    constexpr auto internal = MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT;
    Serial.printf("Weather HTTPS: internal free=%u largest=%u PSRAM free=%u\n",
                  unsigned(heap_caps_get_free_size(internal)), unsigned(heap_caps_get_largest_free_block(internal)),
                  unsigned(heap_caps_get_free_size(MALLOC_CAP_SPIRAM)));
    char url[560];
    snprintf(url, sizeof(url),
             "https://api.open-meteo.com/v1/forecast?latitude=%.2f&longitude=%.2f"
             "&current=temperature_2m,weather_code,precipitation,is_day"
             "&hourly=temperature_2m,weather_code,precipitation_probability"
             "&daily=temperature_2m_max,temperature_2m_min,sunrise,sunset"
             "&minutely_15=rain&forecast_minutely_15=16&forecast_hours=36&forecast_days=2"
             "&timezone=auto&timeformat=unixtime",
             j.where.latitude / 100., j.where.longitude / 100.);
    esp_http_client_config_t cfg{};
    cfg.url = url;
    cfg.event_handler = receive;
    cfg.user_data = &j;
    cfg.timeout_ms = 9000;
    cfg.buffer_size = 1024;
    cfg.buffer_size_tx = 768;
    cfg.crt_bundle_attach = esp_crt_bundle_attach;
    cfg.disable_auto_redirect = true;
    if (auto client = esp_http_client_init(&cfg)) {
        const auto status = esp_http_client_perform(client);
        const int code = esp_http_client_get_status_code(client);
        memory_stage("TLS");
        Serial.printf("Weather stack free=%u\n", unsigned(uxTaskGetStackHighWaterMark(nullptr)));
        esp_http_client_cleanup(client);
        if (status == ESP_OK && code == 200 && !j.overflow && j.length > 0) {
            j.body[j.length] = 0;
            j.success = weather_decode(j.body, j.result);
        }
        if (!j.success)
            Serial.printf("Weather request failed: %s, HTTP %d, bytes=%u, overflow=%d\n",
                          esp_err_to_name(status), code, unsigned(j.length), j.overflow);
    } else {
        Serial.println("Weather HTTPS: client allocation failed");
    }
    complete.store(true, std::memory_order_release);
    vTaskDeleteWithCaps(nullptr);
}
static void retry_later() {
    status_at = -1;
    due = millis() + retry;
    if (retry < 900000)
        retry = retry > 450000 ? 900000 : retry * 2;
}
void weather_setup() {
    Preferences p;
    if (p.begin("mini", true)) {
        WeatherOptions w{};
        if (p.getBytesLength("wx") == sizeof(w) && p.getBytes("wx", &w, sizeof(w)) == sizeof(w)) {
            const int32_t args[] = {w.latitude, w.longitude, w.celsius, w.board, w.mac};
            if (w.enabled == 1)
                weather_options(args, 5, options);
        }
        p.end();
    }
    due = millis();
}
void weather_configure(const WeatherOptions& next) {
    static bool unsaved = false;
    if (!memcmp(&options, &next, sizeof(next)) && !unsaved)
        return;
    if (options.enabled != next.enabled || options.latitude != next.latitude ||
        options.longitude != next.longitude) {
        ++generation;
        current = {};
        status_at = 0;
        alerts = {};
        queued = {};
        due = millis();
        retry = 60000;
    }
    options = next;
    // Settings come again every minute: keep trying until this is saved.
    unsaved = true;
    Preferences p;
    if (p.begin("mini", false)) {
        if (options.enabled)
            unsaved = p.putBytes("wx", &options, sizeof(options)) != sizeof(options);
        else {
            if (p.isKey("wx")) p.remove("wx");
            unsaved = p.isKey("wx");
        }
        p.end();
    }
}
void weather_tick() {
    const uint32_t now = millis();
    if (in_flight && complete.load(std::memory_order_acquire)) {
        if (in_flight->token == generation) {
            auto& value = in_flight->result;
            if (in_flight->success && weather_age(value, time(nullptr)) >= 0 && value.at >= current.at) {
                current = value;
                status_at = time(nullptr);
                due = now + 900000;
                retry = 60000;
                Serial.println("Weather updated");
            } else
                retry_later();
        }
        in_flight->~Job();
        heap_caps_free(in_flight);
        in_flight = nullptr;
    }
    if (!options.enabled || !wifi_clock_valid())
        return;
    const auto wall = time(nullptr);
    struct tm local{};
    if (queued.notice == WeatherNotice::None && localtime_r(&wall, &local))
        queued.begin(alerts.check(current, wall, local.tm_hour), now);
    if (in_flight || int32_t(now - due) < 0 || !WiFi.isConnected())
        return;
    const uint32_t caps = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
    auto* mem = heap_caps_malloc(sizeof(Job), caps);
    if (!mem) {
        retry_later();
        return;
    }
    in_flight = new (mem) Job;
    in_flight->where = options;
    in_flight->token = generation;
    complete.store(false);
    if (xTaskCreateWithCaps(fetch, "weather", 8192, in_flight, 1, nullptr, caps) != pdPASS) {
        in_flight->~Job();
        heap_caps_free(in_flight);
        in_flight = nullptr;
        retry_later();
    }
}
void weather_preview(const Forecast&, WeatherNotice) {}
#else
#include "ui.h"
// The simulator replays a recorded wall clock independently of the host.
int64_t weather_now() {
    int64_t local;
    int format;
    return ui_clock_local(&local, &format) ? local : time(nullptr);
}
void weather_tls_setup() {}
void weather_setup() {}
void weather_configure(const WeatherOptions& next) { options = next; }
bool weather_fetching() { return false; }
void weather_tick() {}
void weather_preview(const Forecast& value, WeatherNotice notice) {
    current = value;
    queued.begin(notice, millis());
}
#endif
