#pragma once

#include "ding.h"

// One slot for the most recent choice. An automatic alert
// cannot displace an explicit preview waiting for its samples.
struct ChimeRequest {
    DingStyle style;
    uint8_t volume;
    float scale;
    uint32_t at;
    bool preview;
    int codec_override = -1;  // only for this serial audition

    int codec() const {
        return codec_override < 0 ? ding_level(volume).codec : codec_override;
    }
};

class ChimeQueue {
    ChimeRequest request{}, armed{};
    bool interrupted = false;
    bool starting_preview = false;
    bool pending = false;
    uint16_t finished = 0, failed = 0;

    static uint16_t clip_bit(DingStyle style) { return 1u << style; }

public:
    bool submit(ChimeRequest r) {
        const bool preview_due = (pending && request.preview) || (armed.volume && armed.preview) || starting_preview;
        if (!r.preview && r.volume && preview_due) return false;
        if (r.volume && (failed & clip_bit(r.style))) return false;
        request = r;
        pending = true;
        return true;
    }

    // Re-evaluate between chunks. Only the renderer owns unfinished samples.
    int next_clip(bool include_soft) const {
        if (pending && request.volume && !(finished & clip_bit(request.style))) return request.style;
        for (int i = 0; i <= DING_CHORD; ++i) {
            if (i == DING_SOFT && !include_soft) continue;
            if (!(finished & clip_bit((DingStyle)i))) return i;
        }
        return -1;
    }

    void finish(DingStyle style, bool ok) {
        finished |= clip_bit(style);
        if (!ok) {
            failed |= clip_bit(style);
            if (pending && request.style == style && request.volume) pending = false;
        }
    }

    bool waiting() const { return pending; }

    // Called on the loop thread under the queue lock. The worker cannot
    // start while unarmed. A different codec setting must wait until the
    // previous clip, its DMA tail and the amp shutdown have finished.
    int prepare_codec(bool allowed, bool playing, uint8_t saved, int applied) {
        if (!allowed || (pending && !request.volume)) dispatch(false);
        const int target = pending ? request.codec() : ding_level(saved).codec;
        if (armed.volume || playing) {
            if (pending && request.preview && target != applied) interrupted = true;
            return -1;
        }
        return target == applied ? -1 : target;
    }

    // The UI thread can revoke pending, ready and already-playing sounds.
    // A late task wake after a cancellation must not start a stale request.
    bool dispatch(bool allowed, int applied = -1) {
        if (!allowed || (pending && !request.volume)) {
            pending = false;
            armed.volume = 0;
            starting_preview = false;
            interrupted = true;
            return false;
        }
        if (!pending || !(finished & clip_bit(request.style))) return false;
        if (applied >= 0 && request.codec() != applied) return false;
        armed = request;
        pending = false;
        interrupted = true;
        return true;
    }

    bool begin(ChimeRequest& out) {
        if (!armed.volume) return false;
        starting_preview = armed.preview;
        out = armed;
        armed.volume = 0;
        interrupted = false;
        return true;
    }

    // Retain preview priority during amplifier startup, until I2S accepts samples.
    void started_or_aborted() { starting_preview = false; }
    bool stop_playback() const { return interrupted; }
};
