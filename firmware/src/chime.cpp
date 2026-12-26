#include "chime.h"
#include <Arduino.h>
#include <atomic>
#include "ESP_I2S.h"
#include "es8311.h"
#include <string.h>
#include <esp_heap_caps.h>
#include <soc/soc_caps.h>
#include "chime_queue.h"

// Shared chime engine. See chime.h. Every board with sound shares one copy of
// the codec setup (ES8311 boards) and the non-blocking playback task.
//
// Render each chime once after setup in the background. Immutable mono
// clips live in PSRAM. A change of sound or volume never blocks the UI or
// competes with the audio DMA deadline. Only the driver needs internal DMA RAM.
//
// A board with no amp-enable line (amp_enable null) keeps the codec's DAC
// muted between dings instead, so its always-on amp doesn't hiss. With
// codec_first (chime.h) the DAC is muted between dings on a switched amp too,
// so the amp never powers up or down into a live signal. A board with no
// codec (es8311_addr 0, a plain I2S amp) scales the samples by its volume
// instead; with no amp_enable either, its amp stays on and the I2S driver's
// auto-clear feeds it silence between dings.

// Share of the ding's own level (it peaks just under full scale): headroom
// for the codec and the small amp. ChimeConfig.volume sets the loudness.
#define DING_GAIN 0.7f
#define CHUNK_FRAMES 512
// ESP_I2S's DMA queue (6 descriptors of 240 frames): ~130 ms at 11025 Hz.
#define I2S_DMA_FRAMES (6 * 240)
// Above the Arduino loop (LVGL); on core 1 where there is one, away from the
// NimBLE host and radio on core 0.
#define CHIME_TASK_PRIORITY 10
#define CHIME_TASK_CORE (portNUM_PROCESSORS > 1 ? 1 : 0)

static I2SClass      i2s;
static ChimeConfig   cfg;
static bool          ready   = false;
static std::atomic_bool playing{false};
static es8311_handle_t es    = nullptr;

static int applied_codec = -1;  // owned by the Arduino loop, like Wire
static float    sample_vol = 1.0f;      // volume applied to the samples (no codec only)
// Publish only complete clips. The worker receives the newest selection,
// including a mute while another clip is playing, at the next chunk boundary.
static int16_t* clips[DING_LAST + 1] = {};
static TaskHandle_t player;
static portMUX_TYPE state_lock = portMUX_INITIALIZER_UNLOCKED;
static ChimeQueue queue;

static bool es8311_setup(void) {
    es = es8311_create(0, cfg.es8311_addr);   // I2C port 0 (shared Wire bus)
    if (!es) return false;
    // mclk_inverted, sclk_inverted, mclk_from_mclk_pin, mclk_frequency, sample_frequency
    const es8311_clock_config_t clk = {
        false, false, true, cfg.sample_rate * 256, cfg.sample_rate
    };
    if (es8311_init(es, &clk, ES8311_RESOLUTION_16, ES8311_RESOLUTION_16) != ESP_OK) return false;
    es8311_sample_frequency_config(es, clk.mclk_frequency, clk.sample_frequency);
    es8311_microphone_config(es, false);
    if (es8311_voice_volume_set(es, cfg.volume, NULL) != ESP_OK) return false;
    applied_codec = cfg.volume;
    if (!cfg.amp_enable || cfg.codec_first) es8311_voice_mute(es, true);   // until a ding plays
    return true;
}

static bool start_i2s(void) {
    i2s.setPins(cfg.bclk, cfg.ws, cfg.dout, cfg.din, cfg.mclk);
    if (i2s.begin(I2S_MODE_STD, cfg.sample_rate, I2S_DATA_BIT_WIDTH_16BIT,
                  I2S_SLOT_MODE_STEREO, I2S_STD_SLOT_BOTH)) return true;
    Serial.println("chime: I2S init failed");
    return false;
}

// idle_off boards: the I2S driver's power-management lock blocks light sleep
// while it runs, and the codec inputs must not float once the pins let go.
static void i2s_park(void) {
    i2s.end();
    const int pins[] = { cfg.mclk, cfg.bclk, cfg.ws, cfg.dout };
    for (int p : pins) {
        if (p < 0) continue;
        pinMode(p, OUTPUT);
        digitalWrite(p, LOW);
    }
}

static int16_t* chunk;  // copied into the I2S driver’s DMA ring

static void render_task(void*) {
    const uint32_t rate = cfg.sample_rate, frames = ding_frames(rate);
    uint32_t cursor[DING_LAST + 1] = {};
    uint32_t chunks = 0;
    for (;;) {
        portENTER_CRITICAL(&state_lock);
        const int i = queue.next_clip(cfg.style == DING_SOFT);
        portEXIT_CRITICAL(&state_lock);
        if (i < 0) break;
        const auto style = (DingStyle)i;
        auto& pcm = clips[i];
        if (!pcm)
            pcm = static_cast<int16_t*>(heap_caps_malloc(frames * sizeof(int16_t),
                                                         MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
        if (pcm) {
            auto& n = cursor[i];
            const uint32_t end = n + CHUNK_FRAMES < frames ? n + CHUNK_FRAMES : frames;
            const float gain = DING_GAIN * ding_headroom(style);
            for (; n < end; ++n) pcm[n] = ding_sample_style(n, rate, gain, style);
            if (++chunks % 4 == 0) vTaskDelay(1);
            if (n < frames) continue;
        } else {
            Serial.printf("chime: no PSRAM for sound %d\n", i);
        }
        portENTER_CRITICAL(&state_lock);
        queue.finish(style, pcm != nullptr);
        portEXIT_CRITICAL(&state_lock);
        if (pcm) Serial.printf("chime: clip %d ready at %lu ms\n", i, (unsigned long)millis());
    }
    vTaskDeleteWithCaps(nullptr);
}

static void started_or_aborted() {
    portENTER_CRITICAL(&state_lock);
    queue.started_or_aborted();
    portEXIT_CRITICAL(&state_lock);
}

static void stream_buffer(const int16_t* pcm, const ChimeRequest& req) {
    const auto frames = ding_frames(cfg.sample_rate);
    for (uint32_t n = 0; n < frames;) {
        portENTER_CRITICAL(&state_lock);
        const bool interrupted = queue.stop_playback();
        portEXIT_CRITICAL(&state_lock);
        if (interrupted) return;
        uint32_t k = 0;
        for (; k < CHUNK_FRAMES && n < frames; k++, n++) {
            const int16_t s = ding_scaled(pcm[n], req.volume);
            const int sample = (int)(s * req.scale);
            chunk[2 * k] = chunk[2 * k + 1] = (int16_t)constrain(sample, -32768, 32767);
        }
        const auto written = i2s.write((uint8_t*)chunk, k * 2 * sizeof(int16_t));
        if (n == k) {
            started_or_aborted();
            if (!written) {
                Serial.println("chime: first I2S write failed");
                return;
            }
            const auto now = millis();
            Serial.printf("chime: first I2S write +%lu ms, level %u%%, style %d, preview %d, request %lu ms, start %lu ms\n",
                          (unsigned long)(now - req.at), req.volume, (int)req.style, req.preview,
                          (unsigned long)req.at, (unsigned long)now);
        }
    }
}

// Amp on (or, without an amp line, the DAC unmuted) only while a ding plays.
// With codec_first both are switched: amp up before the DAC unmutes, DAC
// muted before the amp goes down.
static void output_on(bool on) {
    if (!cfg.codec_first) {
        if (cfg.amp_enable) cfg.amp_enable(on);
        else if (es) es8311_voice_mute(es, !on);
        return;
    }
    if (on) {
        if (cfg.amp_enable) {
            cfg.amp_enable(true);
            delay(2);  // let the amp leave shutdown before unmuting
        }
        if (es) es8311_voice_mute(es, false);
    } else {
        if (es) es8311_voice_mute(es, true);
        if (cfg.amp_enable) {
            if (es) delay(2);  // let the muted output settle before the amp goes off
            cfg.amp_enable(false);
        }
    }
}

static void chime_task(void*) {
    for (;;) {
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
        portENTER_CRITICAL(&state_lock);
        ChimeRequest req;
        const bool play = queue.begin(req);
        const auto* pcm = play ? clips[req.style] : nullptr;
        playing = play;
        portEXIT_CRITICAL(&state_lock);
        if (!play) continue;
        if (cfg.idle_off && !start_i2s()) {
            started_or_aborted();
            Serial.println("chime: I2S restart failed, ding skipped");
            playing = false;
            continue;
        }
        output_on(true);
        delay(8);
        stream_buffer(pcm, req);
        memset(chunk, 0, CHUNK_FRAMES * 2 * sizeof(*chunk));
        i2s.write((uint8_t*)chunk, CHUNK_FRAMES * 2 * sizeof(*chunk));
        delay(I2S_DMA_FRAMES * 1000 / cfg.sample_rate + 5);
        output_on(false);
        if (cfg.idle_off) i2s_park();
        playing = false;
    }
}

static bool setup_codec(void) {
    if (cfg.es8311_addr == 0) {
        sample_vol = (cfg.volume > 100 ? 100 : cfg.volume) / 100.0f;
        return true;
    }
    if (es8311_setup()) return true;
    Serial.println("chime: ES8311 init failed");
    return false;
}

bool chime_init(const ChimeConfig& c) {
    if (!chunk)
        chunk = static_cast<int16_t*>(heap_caps_malloc(CHUNK_FRAMES * 2 * sizeof(int16_t),
                                                       MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
    if (!chunk) return false;
    cfg = c;
    if (cfg.amp_enable) cfg.amp_enable(false);   // amp off until we play

    // codec_first: the codec is set up before I2S starts its MCLK. Rewriting
    // its clock tree while MCLK runs made it NACK about one boot in three on
    // the LCD-3.5-C (ESP_ERR_INVALID_STATE in es8311_clock_config), leaving
    // the board silent. Writing its registers without MCLK worked there.
    const bool ok = cfg.codec_first ? setup_codec() && start_i2s()
                                    : start_i2s() && setup_codec();
    // Also after a failed init: a running I2S would block light sleep for good.
    if (cfg.idle_off) i2s_park();
    if (!ok) return false;
    ready = true;
    Serial.println(es ? "chime: ES8311 ready" : "chime: I2S amp ready (no codec)");
    return true;
}

// A clip becomes visible to the playback task only after the final sample.
// The loop polls cold requests. A warm request dispatches on the same call.
static void dispatch(bool allowed) {
    portENTER_CRITICAL(&state_lock);
    const int target = queue.prepare_codec(allowed, playing.load(), ding_volume(), applied_codec);
    portEXIT_CRITICAL(&state_lock);
    // Only this thread can arm playback. Never hold the spinlock over I2C.
    if (target >= 0) {
        if (es && es8311_voice_volume_set(es, target, NULL) != ESP_OK) return;
        applied_codec = target;
    }
    portENTER_CRITICAL(&state_lock);
    const bool wake = queue.dispatch(allowed, applied_codec);
    portEXIT_CRITICAL(&state_lock);
    if (wake) xTaskNotifyGive(player);
}

static void request_sound(unsigned pick, bool preview, float gain, int codec) {
    if (!ready) {
        Serial.println("chime: audio unavailable");
        return;
    }
    const auto style = pick ? ding_style(pick) : (DingStyle)cfg.style;
    const uint8_t volume = preview && !pick ? 0 : ding_volume();
    const ChimeRequest req{style, volume, gain * sample_vol / DING_GAIN, millis(), preview, codec};
    portENTER_CRITICAL(&state_lock);
    const bool accepted = queue.submit(req);
    portEXIT_CRITICAL(&state_lock);
    if (accepted && player) dispatch(true);
    if (!preview) return;
    portENTER_CRITICAL(&state_lock);
    const bool pending = queue.waiting();
    portEXIT_CRITICAL(&state_lock);
    if (!accepted) Serial.println("preview: clip unavailable");
    else if (pending)
        Serial.printf("preview: waiting for clip %d at %lu ms\n", (int)style, (unsigned long)req.at);
}

void chime_play(unsigned pick, bool preview) {
    request_sound(pick, preview, DING_GAIN, -1);
}

void chime_tick(bool allowed) {
    if (!ready) return;
    if (player) {
        dispatch(allowed && ding_volume());
        return;
    }
    if (xTaskCreatePinnedToCore(chime_task, "chime", 4096, nullptr, CHIME_TASK_PRIORITY, &player,
                                CHIME_TASK_CORE) != pdPASS) {
        ready = false;
        Serial.println("chime: unable to start player");
        return;
    }
    // v2_setup has loaded the NVS volume. Apply it even on a quiet boot.
    dispatch(allowed && ding_volume());
    if (xTaskCreatePinnedToCoreWithCaps(render_task, "chime-render", 2560, nullptr, tskIDLE_PRIORITY, nullptr,
                                       0, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT) != pdPASS) {
        ready = false;
        vTaskDelete(player);
        player = nullptr;
        Serial.println("chime: unable to start clip render");
    }
}

void chime_tune(float g, int volume) {
    if (!ready || playing) return;
    const float gain = !(g >= 0.0f) ? 0.0f : (g > 1.0f ? 1.0f : g);
    const int codec = volume < 0 ? -1 : (volume > 100 ? 100 : volume);
    request_sound(0, false, gain, codec);
}

bool chime_busy(void) { return playing; }
