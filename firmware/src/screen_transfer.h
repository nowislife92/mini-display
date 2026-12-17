#pragma once
#include <stddef.h>
#include <stdint.h>

// The CDC transmit ring is smaller than a frame. Keep each write within
// the free space, and stop if the reader disappears.
template<class Port, class Now, class Pause>
bool screen_transfer(Port& port, const uint8_t* data, size_t size, Now now, Pause pause) {
    uint32_t progress = now();
    while (size) {
        const uint32_t idle = now() - progress;
        if (idle >= 750) return false;
        const int room = port.availableForWrite();
        if (room > 0) {
            size_t n = size_t(room) < size ? size_t(room) : size;
            const size_t sent = port.write(data, n > 2048 ? 2048 : n);
            if (sent) {
                data += sent;
                size -= sent;
                progress = now();
                continue;
            }
        }
        // availableForWrite() only observes the HWCDC ring. If the TX
        // interrupt stalls, flush() rearms it and honours the TX timeout.
        if (idle >= 8) {
            port.flush();
            if (!port) return false;
        }
        pause();
    }
    return true;
}
