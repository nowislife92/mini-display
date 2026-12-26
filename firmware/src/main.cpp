#include <Arduino.h>
#include <Wire.h>
#include <lvgl.h>
#include <ArduinoJson.h>
#include <esp_heap_caps.h>
#include <driver/gpio.h>

#include "memory_stats.h"
#include "weather.h"
#include "screen_transfer.h"
#include "depth.h"
#include "data.h"
#include "ui.h"
#include "wifi_link.h"
#ifdef MINI_CHARGE_PROFILE
extern void power_charge_report();
#endif
#include "ble.h"
#include "performer.h"
#include "mascot.h"
#include "clawd_director.h"
#include "usage_rate.h"
#include "signals.h"
#include "payload.h"
#include "build_info.h"
#include "factory_gate.h"
#include "mini_draw.h"
#ifdef ARDUINO_ARCH_ESP32
#include <esp_system.h>
#include <nvs_flash.h>
#include <soc/soc_caps.h>
#if SOC_USB_SERIAL_JTAG_SUPPORTED
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wvolatile"
#include <hal/usb_serial_jtag_ll.h>
#pragma GCC diagnostic pop
#endif
#endif
#include "idle.h"
#include "idle_cfg.h"
#include "brightness.h"
#include "clawd_prefs.h"
#include "perf.h"
#include "ota.h"
#include "ota_ui.h"

#include "hal/board_caps.h"
#include "hal/display_hal.h"
#include "hal/touch_hal.h"
#include "hal/input_hal.h"
#include "button_action.h"
#include "multi_account.h"
#include "board_v2.h"
#include "board_v2_run.h"
#include "ui_v2.h"
#include "hal/power_hal.h"
#include "hal/imu_hal.h"
#include "hal/sound_hal.h"
#include "hal/board_info_hal.h"

static UsageData usage = {};

// ---- LVGL draw buffers (partial render mode) ----
// PSRAM-equipped boards (S3) can comfortably hold larger strips. PSRAM-free
// boards (e.g. ESP32-C6) allocate from internal SRAM, so we shrink the strip
// — 480×20 RGB565 = 19 KB × 2 buffers = 38 KB, fits beside everything else.
#ifdef BOARD_HAS_PSRAM
#define BUF_LINES 40
#define LV_BUF_CAPS (MALLOC_CAP_SPIRAM)
#else
#define BUF_LINES 20
#define LV_BUF_CAPS (MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT)
#endif
static uint16_t* buf1 = nullptr;
static uint16_t* buf2 = nullptr;

static uint32_t my_tick(void) { return millis(); }

static void my_flush_cb(lv_display_t* disp, const lv_area_t* area, uint8_t* px_map) {
    int32_t w = area->x2 - area->x1 + 1;
    int32_t h = area->y2 - area->y1 + 1;
    if (depth_remember(area->x1, area->y1, w, h, (uint16_t*)px_map))
        display_hal_draw_bitmap(area->x1, area->y1, w, h, (uint16_t*)px_map);
    lv_display_flush_ready(disp);
}

static void rounder_cb(lv_event_t* e) {
    lv_area_t* area = (lv_area_t*)lv_event_get_param(e);
    display_hal_round_area(&area->x1, &area->y1, &area->x2, &area->y2);
}

// Touch policy is driven by IDLE_WAKE_ON_TOUCH:
//   true  → a press edge while asleep wakes the device and the first touch is
//           swallowed (mirrors the button wake-consumption); a press while
//           awake counts as activity.
//   false → touch never counts as activity and is fully swallowed while the
//           panel is dark, so pets/sleeves can't wake it overnight and the
//           director can't act on taps nobody can see.
// A finger is on the panel (after the wake filter below); read by the
// touch-hold re-pair on boards without a PWR button.
static bool touch_down = false;
// The last touch or button press: a casing tap that close to one is the
// finger or the press shaking the board, not a tap (TAP_VETO_MS).
static uint32_t last_input_ms = 0;
#define TAP_VETO_MS 350

static FactoryGate factory;
static bool factory_down = false;
static lv_obj_t* factory_panel = nullptr;
static void draw_factory(lv_event_t* e) {
    lv_layer_t* layer = lv_event_get_layer(e);
    box(layer, 0, 0, 480, 480, THEME_BG);
    factory.shown = true;
    word(layer, 0, 120, FONT(36), THEME_TEXT, "Reset to factory", 480);
    word(layer, 0, 165, FONT(36), THEME_TEXT, "settings?", 480);
    word(layer, 0, 263, FONT(28), THEME_TEXT, "Tap to confirm", 480);
    word(layer, 0, 355, FONT(20), THEME_DIM, "Press PWR to cancel", 480);
}
static void show_factory() {
    v2_block_input(true);
    director_block_scene(true);
    idle_note_activity();
    factory_panel = lv_obj_create(lv_layer_top());
    lv_obj_remove_style_all(factory_panel);
    lv_obj_set_size(factory_panel,480,480);
    lv_obj_add_event_cb(factory_panel,draw_factory,LV_EVENT_DRAW_MAIN,nullptr);
}
static void finish_factory(bool erase, bool usb) {
    const char* id = ble_get_mac_address();
    bool success = false;
#ifdef ARDUINO_ARCH_ESP32
    if (erase) success = nvs_flash_erase() == ESP_OK;
#else
    if (erase) Serial.println("Simulator: factory reset confirmed");
#endif
    char result[96];
    snprintf(result,sizeof(result),"{\"factory\":\"%s\",\"id\":\"%s\"}",
        success ? "done" : erase ? "failed" : "cancelled",id);
    Serial.println(result);
    if (!usb && success && active_link()==3) {
        // The cable is request/reply. Drain one request before reboot so a
        // physical confirmation reaches the Mac, without restoring erased settings.
        const uint32_t began = millis();
        char request[512];
        size_t len = 0;
        while (millis()-began < 3300) {
            if (!Serial.available()) { delay(5); continue; }
            const int ch = Serial.read();
            if (ch == '\r' || ch < 0) continue;
            if (ch != '\n') {
                if (len+1 < sizeof(request)) request[len++] = (char)ch;
                continue;
            }
            request[len] = 0;
            if (request[0]=='{' || (!strncmp(request,"poll-id ",8) && FactoryGate::matches(id,request+8))) {
                Serial.printf("{\"usb\":true,\"ok\":true,\"event\":%s}\n",result);
                break;
            }
            len = 0;
        }
    } else if (!usb) link_send_json(result);
    if (success) {
        Serial.flush();
        delay(450);  // let the already authenticated socket deliver the result
#ifdef ARDUINO_ARCH_ESP32
        ESP.restart();
#endif
    }
    if (factory_panel) lv_obj_delete(factory_panel);
    factory_panel = nullptr;
    v2_block_input(false);
}

static void my_touch_cb(lv_indev_t* indev, lv_indev_data_t* data) {
    uint16_t x, y;
    bool pressed;
    touch_hal_read(&x, &y, &pressed);
    const bool raw_pressed = pressed;
    static bool raw_was = false;
    if (raw_pressed || raw_was) last_input_ms = millis();   // the press, the hold and the release
    raw_was = raw_pressed;

    // The confirming press and its release belong only to this sheet.
    static bool swallow_factory = false;
    factory_down = raw_pressed;
    if (factory.open || swallow_factory) {
        swallow_factory = raw_pressed;
        data->state = LV_INDEV_STATE_RELEASED;
        touch_down = false;
        return;
    }
    if (IDLE_WAKE_ON_TOUCH) {
        static bool touch_was = false;
        static bool touch_wake_swallowed = false;
        if (raw_pressed && !touch_was) {
            // Press edge — consume as wake if asleep.
            if (idle_consume_wake_press()) {
                touch_wake_swallowed = true;
                pressed = false;
            }
        } else if (!raw_pressed && touch_was) {
            // Release edge.
            if (touch_wake_swallowed) {
                touch_wake_swallowed = false;
                pressed = false;
            }
        } else if (raw_pressed && touch_wake_swallowed) {
            // Held finger through wake — keep hiding until release.
            pressed = false;
        }
        touch_was = raw_pressed;
    } else if (idle_is_asleep()) {
        pressed = false;
    }

    touch_down = pressed;
    if (depth_touch(pressed, pressed ? y : 0, ui_scene())) {
        data->state = LV_INDEV_STATE_RELEASED;
        return;
    }
    if (pressed) {
        v2_press_point(x,y);
        data->point.x = x;
        data->point.y = y;
        data->state = LV_INDEV_STATE_PRESSED;
    } else {
        data->state = LV_INDEV_STATE_RELEASED;
    }
}

// Parse a JSON line into UsageData (payload.cpp holds the pure parser).
static bool parse_json(const char* json, UsageData* out, bool* usage_frame) {
    const char* err = nullptr;
    if (!payload_parse(json, out, &err, usage_frame)) {
        Serial.printf("JSON parse error: %s\n", err ? err : "?");
        return false;
    }
    return true;
}

// Forget every bonded host and advertise again, so another computer (or
// this one, after removing the device) can pair. The PWR hold gesture, the
// touch hold on boards without PWR, and the `unpair` serial command all end
// here.
static void clear_pairing(const char* why) {
    Serial.printf("Pair: clearing bonds (%s), advertising\n", why);
    wifi_forget();
    v2_forget();
    ble_clear_bonds();
}

// ---- Serial command buffer ----
#define CMD_BUF_SIZE 513
static bool cmd_overflow = false;
static char serial_frame[501];
static char cmd_buf[CMD_BUF_SIZE];
static int cmd_pos = 0;

static void send_screenshot() {
#ifndef BOARD_HAS_PSRAM
    // A full RGB565 framebuffer doesn't fit in internal SRAM on PSRAM-free
    // boards (e.g. 480×480×2 = 460 KB). Capture is unsupported there.
    Serial.println("SCREENSHOT_UNSUPPORTED");
    return;
#else
    const uint32_t w = board_caps().width;
    const uint32_t h = board_caps().height;
    const uint32_t row_bytes = w * 2;
    const uint32_t buf_size = row_bytes * h;
    uint8_t* sbuf = (uint8_t*)heap_caps_malloc(buf_size, MALLOC_CAP_SPIRAM);
    if (!sbuf) {
        Serial.println("SCREENSHOT_ERR");
        return;
    }

    lv_draw_buf_t draw_buf;
    lv_draw_buf_init(&draw_buf, w, h, LV_COLOR_FORMAT_RGB565, row_bytes, sbuf, buf_size);

    // The full-screen picker and both confirmation screens live above
    // the active screen, including any in-flight depth snapshot.
    const bool covered = ota_ui_visible() || factory.open || ui_v2_picker_on();
    lv_obj_t* shown = covered ? lv_layer_top() : lv_screen_active();
    lv_result_t res = !covered && depth_capture((uint16_t*)sbuf) ? LV_RESULT_OK :
        lv_snapshot_take_to_draw_buf(shown, LV_COLOR_FORMAT_RGB565, &draw_buf);
    if (res != LV_RESULT_OK) {
        heap_caps_free(sbuf);
        Serial.println("SCREENSHOT_ERR");
        return;
    }

    Serial.printf("SCREENSHOT_START %lu %lu %lu\n",
        (unsigned long)w, (unsigned long)h, (unsigned long)buf_size);
    Serial.flush();
#ifdef ARDUINO_ARCH_ESP32
    Serial.setTxTimeoutMs(250);
    const bool complete = screen_transfer(Serial, sbuf, buf_size, [] { return millis(); }, [] { delay(1); });
#else
    const bool complete = Serial.write(sbuf, buf_size) == buf_size;
#endif
    Serial.flush();
    Serial.println();
    Serial.println(complete ? "SCREENSHOT_END" : "SCREENSHOT_ERR");
#ifdef ARDUINO_ARCH_ESP32
    Serial.setTxTimeoutMs(100);
#endif
    heap_caps_free(sbuf);
#endif
}

// Uptime and the CPU's last reset cause distinguish a board restart
// from a Wi-Fi outage. VBUS is the current power source, not a reset cause.
static int boot_reason() {
#ifdef ARDUINO_ARCH_ESP32
    return static_cast<int>(esp_reset_reason());
#else
    return 0;
#endif
}

static void send_info() {
    static const char* names[]={"none","ble","wifi","usb"};
    Serial.printf("{\"env\":\"%s\",\"ver\":\"%s\",\"rev\":\"%s\",\"link\":\"%s\",\"id\":\"%s\","
                  "\"usb\":1,\"usb_wifi\":1,\"ms\":%lu,\"reset\":%d,\"vbus\":%s}\n",
                  CLAWD_ENV, CLAWD_VERSION, board_hal_rev(), names[active_link()], ble_get_mac_address(),
                  (unsigned long)millis(), boot_reason(), power_hal_is_vbus_in() ? "true" : "false");
}

#if defined(ARDUINO_ARCH_ESP32) && SOC_USB_SERIAL_JTAG_SUPPORTED
// Returns the last byte thrown away, a newline when there was none.
static uint8_t usb_drain() {
    uint8_t stale[64], last = '\n';
    for (int i = 0; i < 8 && usb_serial_jtag_ll_rxfifo_data_available(); i++) {
        const int n = usb_serial_jtag_ll_read_rxfifo(stale, sizeof(stale));
        if (n > 0) last = stale[n - 1];
    }
    return last;
}
// The interrupt empties the receive FIFO within microseconds. A packet whose
// interrupt was lost stays there, and the endpoint refuses all later ones
// until the next bus reset.
static void usb_keep_listening() {
    static bool stuck = false;
    static uint32_t since = 0;
    const uint32_t now = millis();
    if (!usb_serial_jtag_ll_rxfifo_data_available() || Serial.available() > 0) {
        stuck = false;
        return;
    }
    if (!stuck) {
        stuck = true;
        since = now;
        return;
    }
    if (now - since < 500) return;
    stuck = false;
    // Part of a command is gone. What is left of it must not run as another.
    cmd_overflow = usb_drain() != '\n';
    cmd_pos = 0;
    usb_serial_jtag_ll_ena_intr_mask(USB_SERIAL_JTAG_INTR_SERIAL_OUT_RECV_PKT | USB_SERIAL_JTAG_INTR_BUS_RESET);
    Serial.println("USB: receive restarted");
}
// After a Mac restart the port can stay listed and carry nothing in either
// direction, and neither a board reboot nor esptool gets through. Only a new
// attachment helps, so let go of D+ like a pulled cable, for long enough that
// a hub sees it. The app asks for this over Wi-Fi (`md.usb`), never the board
// by itself: a quiet port is normal.
static bool usb_detached = false;
static uint32_t usb_detached_at = 0;
void usb_reattach() {
    static bool asked = false;
    if (usb_detached || (asked && millis() - usb_detached_at < 60000)) return;
    asked = usb_detached = true;
    usb_detached_at = millis();
    USB_SERIAL_JTAG.conf0.dp_pullup = 0;
    USB_SERIAL_JTAG.conf0.pad_pull_override = 1;
}
static void usb_finish_reattach() {
    if (!usb_detached || millis() - usb_detached_at < 500) return;
    usb_detached = false;
    usb_drain();
    cmd_pos = 0;
    cmd_overflow = false;
    USB_SERIAL_JTAG.conf0.pad_pull_override = 0;
    USB_SERIAL_JTAG.conf0.dp_pullup = 1;
    usb_serial_jtag_ll_ena_intr_mask(USB_SERIAL_JTAG_INTR_SERIAL_OUT_RECV_PKT | USB_SERIAL_JTAG_INTR_BUS_RESET);
    Serial.println("USB: attached again");
}
#else
static void usb_drain() {}
static void usb_keep_listening() {}
void usb_reattach() {}
static void usb_finish_reattach() {}
#endif

static void check_serial_cmd() {
    while (Serial.available()) {
        char c = Serial.read();
        if (c == '\n' || c == '\r') {
            if (cmd_overflow) {
                cmd_pos=0;cmd_overflow=false;
                Serial.println("{\"usb\":false}");
                continue;
            }
            cmd_buf[cmd_pos] = '\0';
            if (cmd_buf[0]=='{') {
                if (cmd_pos<=500) {
                    memcpy(serial_frame,cmd_buf,cmd_pos+1);
                    cmd_pos=0;
                    return;   // consume exactly one whole frame per main-loop tick
                }
                Serial.println("{\"usb\":false}");
            } else if (!strncmp(cmd_buf,"poll-id ",8)) {
                if (FactoryGate::matches(ble_get_mac_address(),cmd_buf+8)) {
                    cable_poll(true);
                    if (active_link()==3) v2_received();
                }
                else Serial.println("{\"usb\":false}");
            }
            else if (strcmp(cmd_buf, "screenshot") == 0) send_screenshot();
            // Display-only checks. These never provision a network or send a Desk change.
#ifdef MINI_CHARGE_PROFILE
            else if (!strcmp(cmd_buf, "charge"))
                power_charge_report();
#endif
            else if (!strncmp(cmd_buf, "preview ", 8)) {
                v2_preview(cmd_buf + 8);
                Serial.println("Display preview");
            } else if (strcmp(cmd_buf, "chime") == 0 || strcmp(cmd_buf, "buzz") == 0)
                sound_hal_chime();
            else if (strncmp(cmd_buf, "chime ", 6) == 0) {
                // Dev tool for tuning a board's speaker: `chime <gain> [volume]`,
                // e.g. `chime 0.6 70` (one audition).
                float g = 0;
                int v = -1;
                if (sscanf(cmd_buf + 6, "%f %d", &g, &v) >= 1) {
                    sound_hal_tune(g, v);
                    Serial.printf("{\"chime\":{\"gain\":%.2f,\"volume\":%d}}\n", g, v);
                } else {
                    Serial.println("usage: chime [<gain 0..1> [<volume 0..100>]]");
                }
            }
            else if (strcmp(cmd_buf, "wifi check") == 0) wifi_check();
            else if (strcmp(cmd_buf, "mem") == 0) memory_report();
            else if (strcmp(cmd_buf, "info") == 0)  send_info();
            // A casing tap, as if the accelerometer saw one (testing the
            // Desk Status picker); `taps on|off` prints what the detector
            // makes of every jolt, for tuning.
            else if (!strcmp(cmd_buf,"touch trace") || !strcmp(cmd_buf,"touch trace off")) {
                ui_v2_trace(!strcmp(cmd_buf,"touch trace"));
                Serial.println(!strcmp(cmd_buf,"touch trace") ? "touch trace on":"touch trace off");
            }
            else if (strcmp(cmd_buf, "tap") == 0) v2_tap();
            else if (strcmp(cmd_buf, "trace on") == 0) imu_hal_trace(true);
            else if (strcmp(cmd_buf, "trace off") == 0) imu_hal_trace(false);
            else if (strcmp(cmd_buf, "taps on") == 0) imu_hal_tap_log(true);
            else if (strcmp(cmd_buf, "taps off") == 0) imu_hal_tap_log(false);
            else if (strcmp(cmd_buf, "imu") == 0) imu_hal_print();
            else if (strcmp(cmd_buf, "perf") == 0)  perf_print();
            else if (strcmp(cmd_buf, "ble") == 0) ble_print_status();
            else if (strcmp(cmd_buf, "disconnect") == 0) ble_disconnect_all();
            else if (!strncmp(cmd_buf, "factory-reset-id ", 17)) {
                if (!factory.open && !ota_active() && !ota_ui_visible() &&
                    FactoryGate::matches(ble_get_mac_address(),cmd_buf+17)) finish_factory(true,true);
                else Serial.println("{\"factory\":\"rejected\"}");
            }
            else if (!strncmp(cmd_buf, "unpair-id ", 10)) {
                // Verify on this board at the instant of clearing. USB ports can be reused.
                const char* id = ble_get_mac_address();
                const bool match = id && strlen(id) == 17 && !strcmp(id, cmd_buf + 10);
                if (match) clear_pairing("verified USB");
                Serial.printf("{\"unpair\":%s}\n", match ? "true" : "false");
            }
            else if (strcmp(cmd_buf, "unpair") == 0) {
                clear_pairing("serial");
                Serial.println("{\"unpair\":true}");
            }
            else if (strcmp(cmd_buf, "settings") == 0) {
                brightness_report_settings();
                clawd_report_settings();
                v2_report_settings();
            }
            else if (strcmp(cmd_buf, "buttons") == 0) {
                // QA: what the primary, secondary and PWR buttons do (`k1`..`k3`).
                Serial.printf("{\"k1\":%ld,\"k2\":%ld,\"k3\":%ld}\n",
                              (long)button_action_get(BTN_SLOT_PRIMARY),
                              (long)button_action_get(BTN_SLOT_SECONDARY),
                              (long)button_action_get(BTN_SLOT_PWR));
            }
            else if (strncmp(cmd_buf, "ota_ui ", 7) == 0) {
                // QA: `ota_ui <0-100>` shows the firmware-update screen at that
                // percentage, `ota_ui off` hides it (only while no update runs).
                const bool off = strcmp(cmd_buf + 7, "off") == 0;
                const bool ask = strcmp(cmd_buf + 7, "confirm") == 0;
                if (!ota_active()) {
                    if (off) ota_ui_hide();
                    else if (ask) ota_ui_show(OTA_UI_CONFIRM, 24);
                    else ota_ui_show(OTA_UI_RECEIVING, atoi(cmd_buf + 7));
                }
                Serial.printf("{\"ota_ui\":%s}\n", ota_ui_visible() ? "true" : "false");
            }
            else if (strcmp(cmd_buf, "ota_allow") == 0) {
                // QA: allow a firmware update waiting on the board, as a tap
                // or a button press does (USB access can flash it anyway).
                Serial.printf("{\"ota_allow\":%s}\n", ota_allow() ? "true" : "false");
            }
            else if (strncmp(cmd_buf, "clawd ", 6) == 0) {
                const bool ok = director_debug(cmd_buf + 6);
                Serial.printf("{\"clawd\":\"%s\",\"ok\":%s}\n", cmd_buf + 6, ok ? "true" : "false");
            }
            cmd_pos = 0;
        } else if (cmd_pos < CMD_BUF_SIZE - 1) {
            cmd_buf[cmd_pos++] = c;
        } else cmd_overflow=true;
    }
}

// Each board provides this. Must bring up the shared I2C bus (Wire.begin
// with the board's SDA/SCL pins) and any board-private hardware that has
// to settle before display/touch (e.g. an IO expander gating the LCD
// reset line). Called exactly once at the start of setup().
extern "C" void board_init(void);

void setup() {
    // Install the GPIO ISR service first, before Serial and the drivers start
    // their interrupts. On dual-core chips the install runs esp_intr_alloc on
    // the ipc task, whose stack is 1 KB, and an interrupt landing mid-install
    // can overflow it (a boot panic, #264); this early, that is rare.
    // attachInterrupt() accepts the service already being installed.
    gpio_install_isr_service(ARDUINO_ISR_FLAG);

#ifdef ARDUINO_ARCH_ESP32
    // HWCDC defaults to a 256-byte ISR queue. The parser can consume a
    // full 500-byte frame only if the driver retains its final newline.
    // Ordinary allocations (including JSON and transport messages) may
    // use PSRAM. Explicitly internal and DMA allocations keep priority.
    if (psramFound()) heap_caps_malloc_extmem_enable(0);
    Serial.setRxBufferSize(1024);
    // A full capture is 460800 bytes. Keep the USB endpoint supplied even
    // when a radio event preempts the writer for a few milliseconds.
    Serial.setTxBufferSize(2048);
#endif
    Serial.begin(115200);
    // begin() clears every pending USB interrupt, and a packet the Mac sent
    // while the board was starting would jam the endpoint (usb_keep_listening).
#ifndef MINI_TEST_USB_JAM
    usb_drain();
#endif
    Serial.printf("[%lu ms] USB listening, Wi-Fi start\n",millis());
    transport_start();
    memory_begin();
    weather_tls_setup();
    wifi_start();
    memory_stage("wifi");
    Serial.println("{\"ready\":true}");

    board_init();

    display_hal_init();
    display_hal_begin();
    idle_init();        // takes over panel brightness and starts the idle timer
    brightness_init();  // load the user's saved brightness level and apply via idle

    power_hal_init();
    imu_hal_init();
    sound_hal_init();
    touch_hal_init();

    // ---- LVGL ----
    const int W = board_caps().width;
    const int H = board_caps().height;

    lv_init();
    memory_stage("LVGL");
    lv_tick_set_cb(my_tick);

    buf1 = (uint16_t*)heap_caps_malloc(W * BUF_LINES * 2, LV_BUF_CAPS);
    buf2 = (uint16_t*)heap_caps_malloc(W * BUF_LINES * 2, LV_BUF_CAPS);

    lv_display_t* disp = lv_display_create(W, H);
    lv_display_set_color_format(disp, LV_COLOR_FORMAT_RGB565);
    lv_display_set_flush_cb(disp, my_flush_cb);
    lv_display_set_buffers(disp, buf1, buf2, W * BUF_LINES * 2,
                           LV_DISPLAY_RENDER_MODE_PARTIAL);
    lv_display_add_event_cb(disp, rounder_cb, LV_EVENT_INVALIDATE_AREA, NULL);
    depth_init();
    perf_attach(disp, LV_DEF_REFR_PERIOD);

    lv_indev_t* indev = lv_indev_create();
    lv_indev_set_type(indev, LV_INDEV_TYPE_POINTER);
    lv_indev_set_read_cb(indev, my_touch_cb);

    ota_init();         // before ble_init: the INFO characteristic reports the update slot
    Serial.printf("[%lu ms] BLE start\n",millis());
    ble_init();
    memory_stage("BLE");
    input_hal_init();

    theme_prefs_load();  // the saved palette, so the meters are built in it
    ui_init();
    memory_stage("UI");
    director_init();    // rooms + beats; boots on the meters (home)
    v2_setup();         // board v2: icon memory, the tap hook (board_v2_run.h)
    memory_stage("v2");
    clawd_prefs_init();  // the saved device settings, before the app says otherwise

    Serial.printf("Dashboard ready (%s, %dx%d) %lu ms after boot, waiting for data on BLE...\n",
        board_caps().name, W, H, (unsigned long)millis());
    {
        lv_mem_monitor_t mon;
        lv_mem_monitor(&mon);
        Serial.printf("LVGL heap: %u of %u bytes used (%u%%), biggest free block %u\n",
                      (unsigned)(mon.total_size - mon.free_size), (unsigned)mon.total_size,
                      (unsigned)mon.used_pct, (unsigned)mon.free_biggest_size);
    }
}

static ble_state_t last_ble_state = BLE_STATE_INIT;
static int shown_group = 0;   // mood group last logged

// Hold-to-pair gesture: hold the PWR button ~3s, then RELEASE → clear all BLE
// bonds and re-advertise. Clearing on *release* (not while held) is deliberate:
// holding to power the device OFF (AXP hardware shutdown at 8s) must not wipe
// the bond — a power-off hold never releases before shutdown. To stop a
// "chicken-out" release just before 8s from pairing, the gesture disarms at 6s.
//
//   ~1.5s long-press edge → PENDING
//   3.0s (+1500)          → ARMED   (release from here clears bonds)
//   6.0s (+4500)          → DISARMED (no clear; AXP powers off at 8s)
#define PAIR_ARM_AFTER_LONG_MS    1500   // 3.0s total
#define PAIR_DISARM_AFTER_LONG_MS 4500   // 6.0s total
enum pair_state_t { PAIR_IDLE, PAIR_PENDING, PAIR_ARMED };
static pair_state_t pair_state        = PAIR_IDLE;
static uint32_t     pair_long_seen_ms = 0;

static void pair_tick(void) {
    // The update screen takes the button: clearing the bonds under it would
    // end the update. Drain the edges so a hold doesn't arm once it's gone.
    if (ota_ui_visible()) {
        if (pair_state != PAIR_IDLE) Serial.println("Pair: cancelled, a firmware update is on screen");
        pair_state = PAIR_IDLE;
        (void)power_hal_pwr_long_pressed();
        (void)power_hal_pwr_released();
        return;
    }
    if (pair_state == PAIR_IDLE && power_hal_pwr_long_pressed()) {
        pair_state = PAIR_PENDING;
        pair_long_seen_ms = millis();
        (void)power_hal_pwr_released();  // drain any stale release edge
        Serial.println("PWR long-press: hold to ~3s then release to pair");
        return;
    }
    if (pair_state == PAIR_IDLE) return;

    if (power_hal_pwr_released()) {
        if (pair_state == PAIR_ARMED) {
            clear_pairing("PWR hold");
        } else {
            Serial.println("Pair: released too early — cancelled");
        }
        pair_state = PAIR_IDLE;
        return;
    }

    uint32_t held = millis() - pair_long_seen_ms;
    if (pair_state == PAIR_PENDING && held >= PAIR_ARM_AFTER_LONG_MS) {
        pair_state = PAIR_ARMED;
        Serial.println("Pair: armed — release to pair");
    } else if (pair_state == PAIR_ARMED && held >= PAIR_DISARM_AFTER_LONG_MS) {
        pair_state = PAIR_IDLE;  // power-off territory; don't pair
        Serial.println("Pair: disarmed (holding toward power-off)");
    }
}

// Actions run once on the down edge. A wake, confirmation or modal
// consumes the press and cannot also select an action behind it.
static void button_press(ButtonSlot slot) {
    if (idle_consume_wake_press() || ota_button_press() || ota_ui_visible()) return;
    if (director_button(slot == BTN_SLOT_PRIMARY)) return;
    switch (button_action_get(slot)) {
    case BTN_ACT_BRIGHTNESS: v2_brightness(); break;
    case BTN_ACT_DESK_CYCLE: v2_desk_cycle(); break;
    case BTN_ACT_HIDE_OR_NIGHT: v2_hide_or_night(); break;
    case BTN_ACT_NEXT_ACCOUNT: link_send_json("{\"next\":true}"); break;
    }
}

void loop() {
    // Give the receiver and flash first use of the loop. No weather job,
    // scan, transition or animation until success, failure or a lost peer.
    // Bluetooth's local confirmation still needs the normal input handlers.
    if (ota_wifi_receiving(wifi_owner())) {
        wifi_tick();
        ota_tick();
        ota_ui_tick();
        lv_timer_handler();
        delay(1);
        return;
    }
    uint32_t lap = micros();
    idle_tick();
    ota_ui_tick();   // before drawing: back over anything raised since (the screensaver face)
    if (factory_panel && lv_obj_get_child(lv_layer_top(), -1) != factory_panel)
        lv_obj_move_foreground(factory_panel);
    perf_phase(P_PRELUDE, lap);
    const auto scene = factory.open || idle_is_asleep() ? Scene::Blocked : ui_scene();
    // Seat Clawd before taking a sheet snapshot. A full-size walk or
    // lurk from Home would otherwise cover the title for the whole slide.
    if (sheet(scene)) director_block_scene(true);
    const bool was_moving = depth_moving();
    const bool sampling = was_moving && board_parallel([] {
        power_hal_tick();
        imu_hal_tick();
    });
    depth_tick(scene);
    if (sampling) board_join();
    lap = micros();
    lv_timer_handler();
    ui_v2_tick();
    director_block_scene(factory.open || !ui_v2_home_ready() || ui_scene() != Scene::Home || depth_busy());
    perf_phase(P_UI, lap);
    lap = micros();
    ble_tick();
    wifi_tick();
    ota_tick();
    if (ota_wifi_receiving(wifi_owner())) return;
    perf_phase(P_RADIO, lap);
    lap = micros();
    // If the first frame ran alongside a snapshot, service the FIFO on
    // the very next frame. The 128-sample FIFO holds over 280 ms.
    const bool poll = !sampling && (was_moving || !depth_moving());
    if (poll) power_hal_tick();
    perf_phase(P_POWER, lap);
    lap = micros();
    if (poll) imu_hal_tick();
    perf_phase(P_IMU, lap);
    lap = micros();
    sound_hal_tick(v2_sound_ok());
    performer_tick();
    mascot_tick();
    director_tick();
    if (director_take_dismissed()) link_send_json("{\"dismiss\":true}");
    // Rotation transition (blank + ramp) would fight the idle fade — skip
    // ticks while the panel is dark. A rotation that happens during sleep
    // is detected by the next tick after wake and ramped in then.
    if (!idle_is_asleep()) display_hal_tick();

    bool left = input_hal_is_held(INPUT_BTN_PRIMARY);
    bool right = input_hal_is_held(INPUT_BTN_SECONDARY);
    const bool installing = ota_active() || ota_ui_visible();
    if (factory.chord(millis(),left,right,installing,factory_down)) show_factory();
    bool consume_buttons = factory.open || factory.fired || (left && right);
    if (factory.open) {
        idle_note_activity();
        const auto action=factory.tick(millis(),factory_down,power_hal_pwr_pressed() || installing);
        if (action!=FactoryGate::None) finish_factory(action==FactoryGate::Erase,false);
    }

    // Remember physical edges even during the two-button reset gesture.
    // Releasing one of two held buttons must not trigger the other one.
    static bool was_left, was_right;
    if (left || right || was_left || was_right) last_input_ms = millis();
    if (!consume_buttons) {
        if (left && !was_left) button_press(BTN_SLOT_PRIMARY);
        if (right && !was_right) button_press(BTN_SLOT_SECONDARY);
        if (power_hal_pwr_pressed()) {
            last_input_ms = millis();
            button_press(BTN_SLOT_PWR);
        }
        pair_tick();
    }
    was_left = left;
    was_right = right;

    ble_state_t bs = link_state();
    ui_v2_transport(displayed_link());
    if (bs != last_ble_state) {
        last_ble_state = bs;
        idle_set_computer_linked(bs == BLE_STATE_CONNECTED);
        v2_link(bs == BLE_STATE_CONNECTED);
    }
    // Taps on the casing (the IMU's tap detector): the Desk Status picker.
    // Not the jolt of a touch or a button press just now, nor the board's own
    // chime, nor while a firmware update has the screen.
    {
        static uint32_t chime_heard_ms = 0;
        const uint32_t now = millis();
        if (sound_hal_busy()) chime_heard_ms = now;
        const uint8_t taps = imu_hal_take_taps();
        const bool vetoed = touch_down || now - last_input_ms < TAP_VETO_MS ||
                            now - chime_heard_ms < TAP_VETO_MS || ota_ui_visible() || factory.open;
        if (taps && (vetoed || !ui_v2_desk_ready())) Serial.printf("[tap] %u ignored (touch, button or chime)\n", taps);
        else if (v2_knocks_enabled()) for (uint8_t i = 0; i < taps; i++) v2_tap();
    }
    // No list for MA_TTL_MS (the official app never sends one), no chats for
    // 90 s: the screens step back on their own (board_v2_run).
    v2_tick();

    static int last_pct=-2;
    const int pct=power_hal_battery_pct();
    if (last_pct!=pct){ble_set_battery_level(pct);last_pct=pct;}

    // Report the gauge over whichever link is actually carrying usage.
    static uint32_t power_at = 0;
    static int power_link = 0;
    const int route = active_link();
    static int64_t last_weather = 0;
    if (route && (route != power_link || last_weather != weather_status() || uint32_t(millis() - power_at) >= 30000)) {
        last_weather = weather_status();
        char status[96], wx[40] = "";
        const auto& forecast = weather_reading();
        if (weather_settings().enabled && weather_age(forecast, weather_now()) >= 0)
            snprintf(wx, sizeof(wx), ",\"wx\":[%d,%u]", forecast.now, unsigned(forecast.code));
        snprintf(status, sizeof(status), "{\"battery\":%d,\"vbus\":%s,\"wx_at\":%lld%s}", pct,
                 power_hal_is_vbus_in() ? "true" : "false", (long long)last_weather, wx);
        link_send_json(status);
        power_at = millis();
    }
    power_link = route;
    usb_finish_reattach();
    usb_keep_listening();
    check_serial_cmd();

    const bool usb = serial_frame[0]!=0;
    const char* lan = usb ? nullptr : wifi_take();
    if (usb || lan || ble_has_data()) {
        const int source=usb?3:lan?2:1;
        const char* json = usb ? serial_frame : lan ? lan : ble_get_data();
        auto reply=[source](const char* text){transport_reply(source,text);};
        AccountList list;
        bool usage_frame = false;
        // Board v2's writes (chats, Desk Status, icons, night, brightness) are
        // writes of their own, routed by their top-level key.
        const WriteKind v2_kind = v2_classify(json);
        // The account list is a write of its own (`{"ma":[…]}`), never a
        // usage payload: it must not reach parse_json, which would read it
        // as "no data". A panel without room for the cards takes it and
        // keeps the usage cards.
        if (v2_kind == W_FACTORY) {
            JsonDocument request;
            const bool ok = !usb && (lan || ble_provision_allowed()) && !deserializeJson(request,json) &&
                FactoryGate::matches(ble_get_mac_address(),request["factory"].as<const char*>()) &&
                factory.ask(millis(),ota_active() || ota_ui_visible(),factory_down);
            if (ok) show_factory();
            const char* reply=ok ? "{\"aux\":true}" : "{\"err\":true}";
            if (usb) cable_poll(false); else if (lan) wifi_send(reply); else ble_send_json(reply);
        } else if (v2_kind == W_WIFI) {
            if (usb) cable_poll(wifi_provision(json, true));
            else if (lan || !ble_provision_allowed() || !wifi_provision(json)) {
                if (lan)
                    wifi_send("{\"err\":true}");
                else
                    ble_send_json("{\"wifi\":{\"ok\":false,\"err\":\"setup\"}}");
            }
        } else if (!strcmp(json, "{\"beat\":1}")) {
            if (lan) {
                char beat[501];
                const int prefix = snprintf(beat, sizeof(beat), "{\"beat\":1,\"rssi\":%d,\"ver\":\"%s\","
                         "\"env\":\"%s\",\"slot\":%lu,\"running\":%lu,\"pending\":%s,\"battery\":%d,"
                         "\"ms\":%lu,\"reset\":%d,\"vbus\":%s,", wifi_strength(), CLAWD_VERSION,
                         CLAWD_ENV, (unsigned long)ota_slot_size(), (unsigned long)ota_running(), ota_pending() ? "true" : "false", pct,
                         (unsigned long)millis(), boot_reason(), power_hal_is_vbus_in() ? "true" : "false");
                if (prefix > 0 && size_t(prefix) < sizeof(beat)-2) {
                    memory_fields(beat+prefix,sizeof(beat)-prefix-1);
                    strlcat(beat,"}",sizeof(beat));
                }
                wifi_send(beat);
            } else if (!usb) ble_send_json("{\"beat\":1}");
            else cable_poll(true);
            if (source==active_link()) v2_received();
        } else if (v2_kind != W_NONE && v2_kind != W_LIST) {
            // Only from the link that's up, like the list.
            bool ok = true;
            if (usb || link_state() == BLE_STATE_CONNECTED) ok = v2_on_write(v2_kind, json);
            if (ok && (usb || link_state() == BLE_STATE_CONNECTED)) v2_received();
            if (ok)
                reply("{\"aux\":true}");
            else
                reply("{\"err\":true}");
        } else if (account_list_parse(json, &list)) {
            // Only from the link that's up: a list that arrived just before
            // a disconnect belonged to the computer that left.
            if (usb || link_state() == BLE_STATE_CONNECTED) {
                v2_received();
                account_list_set(&list, millis());
                v2_list_changed();
            }
            reply("{\"aux\":true}");
        } else if (parse_json(json, &usage, &usage_frame)) {
            v2_received();
            // Fast + slow clock bookkeeping: rate sample (replays skipped),
            // hook activity lift, event dedupe. See signals.h.
            const SignalsUpdate sig = signals_ingest(&usage);
            // The account on the device; another one (a button, the app's
            // choice, its most recent account changing) is named for a moment.
            const bool session_reset = sig.session_reset;
            const int g_before = sig.group_before;
            const int g_after  = sig.group_after;
            shown_group = g_after;
            if (sig.event_fired)
                Serial.printf("[%lu] hook event '%c' (#%lu)\n", (unsigned long)millis(),
                              sig.event ? sig.event : '?', (unsigned long)sig.event_seq);
            // Display sleep first: the quiet hours this payload brings also
            // decide whether its own chimes sound.
            if (usage.display_sleep >= 0) display_sleep_set((DisplaySleepMode)usage.display_sleep);
            if (usage.quiet_hours.begins_in_min) idle_set_quiet_hours(usage.quiet_hours);
            // Settings that come without quiet hours turn them off (the app sends
            // them only while they're on): the chimes mustn't stay muted.
            else if (usage.display_sleep >= 0) idle_set_quiet_hours(QuietHours{ 0, 0 });
            // 5-hour session limit refilled → ding so the user knows they can
            // use Claude again (no-op on boards without sound). Gated on the
            // app's opt-in `c` (reset_chime); the `chime` serial cmd ignores it.
            if (session_reset && usage.chime && v2_sound_ok()) {
                Serial.println("session reset detected — chime");
                v2_chime(1);
            }
            // Claude Code hook fired on the host: the same ding. Not gated on
            // `c`: the app only sets `b` when its alert chime is on.
            if (usage.beep && v2_sound_ok()) {
                Serial.println("attention — chime");
                v2_chime(4);
            }
            if (usage.pace_marker >= 0) pace_marker_set(usage.pace_marker != 0);
            if (usage.reset_time >= 0)  reset_time_set((ResetTimeMode)usage.reset_time);
            if (usage.screensaver >= 0) screensaver_set(usage.screensaver);
            if (usage.tap_face >= 0 && (usage.tap_face != 0) != tap_face_get()) {
                tap_face_set(usage.tap_face != 0);
                ui_v2_toggle(ToggleIcon::Face, "Big face", usage.tap_face != 0);
            }
            const bool remapped =
                (usage.btn_primary >= 0 && usage.btn_primary != button_action_get(BTN_SLOT_PRIMARY)) ||
                (usage.btn_secondary >= 0 && usage.btn_secondary != button_action_get(BTN_SLOT_SECONDARY)) ||
                (usage.btn_pwr >= 0 && usage.btn_pwr != button_action_get(BTN_SLOT_PWR));
            if (remapped && ui_v2_showing()) ui_v2_toast("Buttons saved", nullptr);
            if (usage.btn_primary >= 0)   button_action_set(BTN_SLOT_PRIMARY, usage.btn_primary);
            if (usage.btn_secondary >= 0) button_action_set(BTN_SLOT_SECONDARY, usage.btn_secondary);
            if (usage.btn_pwr >= 0)       button_action_set(BTN_SLOT_PWR, usage.btn_pwr);
            if (usage.has_theme) theme_set(usage.theme);
            if (usage.has_fable_color) fable_color_set(usage.fable_color);
            v2_usage(usage);
            ui_update(&usage);
            if (usage_frame) ota_on_payload(source);   // a freshly updated image can be kept (ota.h)
            // A prompt (or you're back after a gap): you're at the computer,
            // so a dimmed or dark panel wakes before Clawd notices you. A
            // Stop or tool activity doesn't: Claude working alone isn't you.
            // Display sleep keeps the panel dark through it (display_sleep.h).
            if (sig.event_fired && (sig.event == 'p' || sig.event == 'b'))
                idle_note_activity();
            if (usage.liveliness > 0) liveliness_set(usage.liveliness);
            if (usage.attn_anim_s >= 0) attn_anim_set(usage.attn_anim_s);
            director_on_payload(&usage, &sig);
            if (usage.alert_msg[0]) {
                Serial.println("attention — mascot");
                idle_note_activity();
                ui_v2_question(usage.alert_msg);
            }
            if (usage.alert_clear) ui_v2_question(nullptr);
            if (g_after != g_before)
                Serial.printf("usage rate: group %d -> %d (s=%.2f%%)\n",
                    g_before, g_after, usage.session_pct);
            reply("{\"ack\":true}");
        } else {
            reply("{\"err\":true}");
        }
    }

    serial_frame[0]=0;
    // The mood group also moves without a payload: the 15-min window decays
    // to Idle on its own and a hook activity lift expires. Nothing needs to
    // react (the corner and the performer read the group when they pick), but log
    // it so the serial trace matches what Clawd does.
    {
        static uint32_t last_check = 0;
        if (millis() - last_check >= 1000) {
            last_check = millis();
            const int g = usage_rate_group();
            if (g != shown_group) {
                Serial.printf("usage rate: group %d -> %d (decay)\n", shown_group, g);
                shown_group = g;
            }
        }
    }

    perf_phase(P_EVENTS, lap);
    delay(depth_busy() ? 1 : board_loop_ms(board_caps()));
}
