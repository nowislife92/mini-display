#include <unity.h>
#include "screen_transfer.h"
void setUp() {}
void tearDown() {}

struct Port {
    size_t queued = 0;
    bool connected = true;
    unsigned flushes = 0;
    explicit operator bool() const { return connected; }
    int availableForWrite() { return 4096 - queued; }
    size_t write(const uint8_t*, size_t n) {
        TEST_ASSERT_TRUE(n && n <= 2048 && n <= size_t(availableForWrite()));
        // Also exercise short writes, including an odd trailing byte.
        n = n > 1111 ? 1111 : n;
        queued += n;
        return n;
    }
    void flush() {
        flushes++;
        if (connected) queued = 0;
    }
};
static const uint8_t pixels[5001] = {};

static void stalled_ring_needs_a_kick() {
    Port port;
    uint32_t time = 0xfffffffcu;
    TEST_ASSERT_TRUE(screen_transfer(port, pixels, sizeof(pixels), [&]{return time;}, [&]{++time;}));
    TEST_ASSERT_EQUAL(1, port.flushes);
    TEST_ASSERT_EQUAL(sizeof(pixels) - 4096, port.queued);
}
static void lost_host_aborts() {
    Port port;
    port.connected = false;
    uint32_t time = 0;
    TEST_ASSERT_FALSE(screen_transfer(port, pixels, sizeof(pixels), [&]{return time;}, [&]{++time;}));
    TEST_ASSERT_TRUE(time < 750);
}
int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(stalled_ring_needs_a_kick);
    RUN_TEST(lost_host_aborts);
    return UNITY_END();
}
