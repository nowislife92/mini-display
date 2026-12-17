#include "../../hal/display_hal.h"
#include "../../hal/imu_hal.h"
#include "../../depth.h"
#include "../../brightness.h"
#include "board.h"
#include <Arduino.h>
#include <Arduino_GFX_Library.h>
#include <esp_heap_caps.h>
#include <lvgl.h>

// Render strip used when rotating in software. Sized to the largest LVGL
// partial flush we ever do (LCD_WIDTH × BUF_LINES, set in main.cpp).
#define ROT_BUF_LINES 40
static uint16_t* rot_buf = nullptr;

static Arduino_DataBus* bus = nullptr;
static Arduino_CO5300*  gfx = nullptr;

// The graphics library can share its QSPI bus. The second device only
// writes pixel data. It uses the same clock and bus mode as the panel.
static constexpr int STREAM_ROWS = 4;
static constexpr int STREAM_PIXELS = LCD_WIDTH * STREAM_ROWS;
static spi_device_handle_t stream;
static uint16_t* dma[2];

static void stream_init() {
    spi_device_interface_config_t config{};
    config.command_bits = 8;
    config.address_bits = 24;
    config.clock_speed_hz = ESP32QSPI_FREQUENCY;
    config.spics_io_num = -1;
    config.flags = SPI_DEVICE_HALFDUPLEX;
    config.queue_size = 1;
    if (spi_bus_add_device(ESP32QSPI_SPI_HOST, &config, &stream) != ESP_OK) return;
    for (auto& buf : dma) {
        buf = (uint16_t*)heap_caps_aligned_alloc(16, STREAM_PIXELS * 2, MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL);
        if (!buf) {
            heap_caps_free(dma[0]);
            spi_bus_remove_device(stream);
            stream = nullptr;
            return;
        }
    }
    Serial.printf("Display: streaming with two %d-byte DMA buffers\n", STREAM_PIXELS * 2);
}

void display_hal_init(void) {
    bus = new Arduino_ESP32QSPI(
        LCD_CS, LCD_SCLK, LCD_SDIO0, LCD_SDIO1, LCD_SDIO2, LCD_SDIO3, true /* share with the frame streamer */);
    // CO5300 constructor: (bus, rst, rotation, w, h, col_offset1..2, row_offset1..2)
    gfx = new Arduino_CO5300(
        bus, LCD_RESET, 0 /* rotation handled in software */,
        LCD_WIDTH, LCD_HEIGHT, 0, 0, 0, 0);
}

void display_hal_begin(void) {
    gfx->begin();
    stream_init();
    gfx->fillScreen(0x0000);
    gfx->setBrightness(200);

    // Allocate rotation strip (PSRAM). Sized to match main.cpp's BUF_LINES.
    rot_buf = (uint16_t*)heap_caps_malloc(LCD_WIDTH * ROT_BUF_LINES * 2, MALLOC_CAP_SPIRAM);
}

void display_hal_set_brightness(uint8_t level) {
    if (gfx) gfx->setBrightness(level);
}

// Rotate a w×h strip into rot_buf and compute destination coordinates on the
// 480×480 panel. Src is row-major over the rectangle (sx, sy, w, h).
static void rotate_strip(const uint16_t* src, int32_t w, int32_t h,
                         int32_t sx, int32_t sy, uint8_t r,
                         int32_t* dx, int32_t* dy, int32_t* dw, int32_t* dh) {
    const int S = LCD_WIDTH;

    switch (r) {
    case 1: // 90° CW: (x,y) -> (S-1-y, x)
        *dw = h; *dh = w;
        *dx = S - sy - h;
        *dy = sx;
        for (int32_t y = 0; y < h; y++) {
            for (int32_t x = 0; x < w; x++) {
                rot_buf[x * h + (h - 1 - y)] = src[y * w + x];
            }
        }
        break;
    case 2: // 180°: (x,y) -> (S-1-x, S-1-y)
        *dw = w; *dh = h;
        *dx = S - sx - w;
        *dy = S - sy - h;
        for (int32_t y = 0; y < h; y++) {
            for (int32_t x = 0; x < w; x++) {
                rot_buf[(h - 1 - y) * w + (w - 1 - x)] = src[y * w + x];
            }
        }
        break;
    case 3: // 270° CW: (x,y) -> (y, S-1-x)
        *dw = h; *dh = w;
        *dx = sy;
        *dy = S - sx - w;
        for (int32_t y = 0; y < h; y++) {
            for (int32_t x = 0; x < w; x++) {
                rot_buf[(w - 1 - x) * h + y] = src[y * w + x];
            }
        }
        break;
    default:
        *dx = sx; *dy = sy; *dw = w; *dh = h;
        break;
    }
}

static uint8_t frame_quadrant=0;
uint8_t displayed_rotation(){return frame_quadrant;}

static bool stream_bitmap(int x, int y, int w, int h, const uint16_t* pixels, bool reverse);

void display_hal_draw_bitmap(int32_t x, int32_t y, int32_t w, int32_t h,
                             const uint16_t* pixels) {
    if (!gfx) return;
    const uint8_t r=frame_quadrant;
    // The common 0/180 degree cases need no transposition. Use the same
    // pipelined pixel path for LVGL strips as for the large transitions.
    if (stream && (r == 0 || r == 2) && (w * h) % 4 == 0 && w * h >= 512) {
        const int left = r == 2 ? LCD_WIDTH - x - w : x;
        const int top = r == 2 ? LCD_HEIGHT - y - h : y;
        if (stream_bitmap(left, top, w, h, pixels, r == 2)) return;
    }
    if (r == 0 || !rot_buf) {
        gfx->draw16bitRGBBitmap(x, y, (uint16_t*)pixels, w, h);
        return;
    }
    int32_t dx, dy, dw, dh;
    rotate_strip(pixels, w, h, x, y, r, &dx, &dy, &dw, &dh);
    gfx->draw16bitRGBBitmap(dx, dy, rot_buf, dw, dh);
}

// On rotation change, blank the panel, force a full LVGL redraw at the new
// orientation, then ramp brightness back up over ~125ms so the transition
// reads as deliberate.
void display_hal_tick(void) {
    static uint8_t  last_rotation = 0;
    static uint8_t  ramp_step = 0;     // 0=idle, 1..4=ramping
    static uint32_t ramp_last = 0;

    uint8_t rot = rot_buf ? imu_hal_rotation_quadrant() : 0;
    if (rot != last_rotation && !depth_busy()) {
        display_hal_set_brightness(0);
        frame_quadrant = last_rotation = rot;
        lv_obj_invalidate(lv_screen_active());
        ramp_step = 1;
        return;
    }

    if (ramp_step == 0) return;
    uint32_t now = millis();
    if (now - ramp_last < 25) return;
    ramp_last = now;

    // Ramp back to the user's chosen brightness (not a hardcoded level), so a
    // physical rotation doesn't reset what they set via PWR-short-press.
    static const uint8_t pct[] = {30, 60, 85, 100};
    uint8_t target = brightness_get();
    display_hal_set_brightness((uint8_t)(((uint16_t)target * pct[ramp_step - 1]) / 100));
    if (ramp_step >= 4) ramp_step = 0;
    else                ramp_step++;
}

// CO5300 requires even-aligned flush regions.
void display_hal_round_area(int32_t* x1, int32_t* y1, int32_t* x2, int32_t* y2) {
    *x1 = *x1 & ~1;
    *y1 = *y1 & ~1;
    *x2 = *x2 | 1;
    *y2 = *y2 | 1;
}

// The CO5300 accepts a window command followed by a single quad-data
// transaction. Continue it with the chip select held low between buffers.
static void frame_window(int x, int y, int w, int h) {
    gfx->startWrite();
    gfx->writeAddrWindow(x, y, w, h);
    gfx->endWrite();
    spi_device_acquire_bus(stream, portMAX_DELAY);
    digitalWrite(LCD_CS, LOW);
}
static void frame_end() {
    digitalWrite(LCD_CS, HIGH);
    spi_device_release_bus(stream);
}
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC optimize("O3")
#endif
static void swap_order(uint16_t* p, int count, bool reverse) {
    auto* words = reinterpret_cast<uint32_t*>(p);
    if (reverse) {
        for (int j = 0; j < count / 4; ++j) {
            const int k = count / 2 - 1 - j;
            const auto first = words[j];
            words[j] = __builtin_bswap32(words[k]);
            words[k] = __builtin_bswap32(first);
        }
    } else {
        for (int j = 0; j < count / 2; ++j) {
            const auto word = words[j];
            words[j] = (word & 0xff00ff) << 8 | ((word >> 8) & 0xff00ff);
        }
    }
}
static bool submit(spi_transaction_ext_t& txn, uint16_t* pixels, int count, bool first) {
    txn.base.flags = SPI_TRANS_MODE_QIO;
    if (!first)
        txn.base.flags |= SPI_TRANS_VARIABLE_CMD | SPI_TRANS_VARIABLE_ADDR | SPI_TRANS_VARIABLE_DUMMY;
    txn.base.cmd = 0x32;
    txn.base.addr = 0x003c00;
    txn.base.tx_buffer = pixels;
    txn.base.length = count * 16;
    return spi_device_polling_start(stream, &txn.base, portMAX_DELAY) == ESP_OK;
}

static bool stream_bitmap(int x, int y, int w, int h, const uint16_t* pixels, bool reverse) {
    const int total = w * h;
    spi_transaction_ext_t txn{};
    frame_window(x, y, w, h);
    bool ok = true;
    for (int at = 0, i = 0; at < total; at += STREAM_PIXELS, ++i) {
        const int n = min(STREAM_PIXELS, total - at);
        uint16_t* dst = dma[i & 1];
        memcpy(dst, pixels + (reverse ? total - at - n : at), n * 2);
        swap_order(dst, n, reverse);
        if ((i && spi_device_polling_end(stream, portMAX_DELAY) != ESP_OK) ||
            !submit(txn, dst, n, i == 0)) {
            ok = false;
            break;
        }
    }
    if (ok) ok = spi_device_polling_end(stream, portMAX_DELAY) == ESP_OK;
    frame_end();
    return ok;
}

bool display_hal_frame(DisplayRows fill, void* context) {
    if (!rot_buf || !stream) {
        // A missing DMA buffer must never strand the display mid-transition.
        if (!rot_buf) return false;
        for (int y = 0; y < LCD_HEIGHT; y += ROT_BUF_LINES) {
            auto* tmp = rot_buf + LCD_WIDTH * ROT_BUF_LINES / 2;
            for (int off : {0, ROT_BUF_LINES / 2}) {
                fill(y + off, ROT_BUF_LINES / 2, tmp, context);
                display_hal_draw_bitmap(0, y + off, LCD_WIDTH, ROT_BUF_LINES / 2, tmp);
            }
        }
        return true;
    }
    const uint8_t r = frame_quadrant;
    const bool vertical = (r & 1) != 0;
    spi_transaction_ext_t txn{};
    const int strips = LCD_HEIGHT / STREAM_ROWS;
    for (int i = 0; i < strips; ++i) {
        const int y = (r == 2 ? strips - 1 - i : i) * STREAM_ROWS;
        uint16_t* dst = dma[i & 1];
        if (vertical) {
            // One logical strip is a column on glass. Transpose and swap
            // bytes in the same copy to the unused internal buffer.
            fill(y, STREAM_ROWS, rot_buf, context);
            for (int x = 0; x < LCD_WIDTH; ++x) {
                for (int k = 0; k < STREAM_ROWS; ++k) {
                    int idx = r == 1 ? x * STREAM_ROWS + STREAM_ROWS - 1 - k :
                                       (LCD_WIDTH - 1 - x) * STREAM_ROWS + k;
                    dst[idx] = __builtin_bswap16(rot_buf[k * LCD_WIDTH + x]);
                }
            }
        } else {
            fill(y, STREAM_ROWS, dst, context);
            swap_order(dst, STREAM_PIXELS, r == 2);
        }
        if (i) {
            if (spi_device_polling_end(stream, portMAX_DELAY) != ESP_OK) {
                frame_end();
                return false;
            }
            if (vertical) frame_end();
        }
        if (vertical) frame_window(r == 1 ? LCD_WIDTH-y-STREAM_ROWS : y, 0, STREAM_ROWS, LCD_HEIGHT);
        else if (!i) frame_window(0, 0, LCD_WIDTH, LCD_HEIGHT);
        if (!submit(txn, dst, STREAM_PIXELS, !i || vertical)) {
            frame_end();
            return false;
        }
    }
    const bool ok = spi_device_polling_end(stream, portMAX_DELAY) == ESP_OK;
    frame_end();
    return ok;
}
