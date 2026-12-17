#pragma once

// The AMOLED streams chimes through its ES8311 codec. The simulator logs requests.
//
// Playback is non-blocking: sound_hal_chime() only *queues* the sound and
// returns immediately, so the LVGL render loop never stalls.

void sound_hal_init(void);
void sound_hal_tick(bool allowed = true);
void sound_hal_chime(unsigned pick = 0, bool preview = false);
// Speaker tuning (`chime <gain> [volume]`): try a gain (0..1) and codec volume (0..100,
// < 0 keeps it) until reboot, and play the ding.
void sound_hal_tune(float gain, int volume);

// The chime is playing now (its own vibration mustn't read as a tap).
// Boards without a chime: never.
bool sound_hal_busy(void);
