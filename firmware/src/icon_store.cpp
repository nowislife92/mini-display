#include "icon_store.h"

#include <ArduinoJson.h>
#include <string.h>

#define ICON_CHUNKS_MAX 64
#define ICON_PINS_MAX 4
#define ICON_ASKED_MAX 8

struct Slot {
    char     key[ICON_KEY_MAX + 1];   // "" = empty
    uint32_t used;                    // the use counter when last stored or read
};

static uint8_t* slot_mem = nullptr;   // slots back to back, then the assembly buffer
static uint8_t  slot_count = 0;
static Slot     slots[ICON_SLOTS_MAX];
static uint32_t use_tick = 0;
static void   (*evict_cb)(const char*) = nullptr;

// The icon being assembled.
static bool    asm_active = false;
static char    asm_key[ICON_KEY_MAX + 1];
static int     asm_next = 0, asm_of = 0;
static size_t  asm_off = 0;

static char pins[ICON_PINS_MAX][ICON_KEY_MAX + 1];
static uint8_t pin_count = 0;

struct Asked { char key[ICON_KEY_MAX + 1]; uint32_t at_ms; };
static Asked   asked[ICON_ASKED_MAX];
static uint8_t asked_count = 0;

static uint8_t* slot_data(int i) { return slot_mem + (size_t)i * ICON_BYTES; }
static uint8_t* asm_buf(void) { return slot_mem + (size_t)slot_count * ICON_BYTES; }

static void copy_key(char* dst, const char* src) {
    strncpy(dst, src ? src : "", ICON_KEY_MAX);
    dst[ICON_KEY_MAX] = '\0';
}

static int find_slot(const char* key) {
    if (!key || !key[0]) return -1;
    for (int i = 0; i < slot_count; i++)
        if (slots[i].key[0] && !strncmp(slots[i].key, key, ICON_KEY_MAX)) return i;
    return -1;
}

static bool pinned(const char* key) {
    for (int i = 0; i < pin_count; i++)
        if (!strncmp(pins[i], key, ICON_KEY_MAX)) return true;
    return false;
}

void icon_store_init(uint8_t* mem, size_t bytes) {
    slot_mem = nullptr;
    slot_count = 0;
    if (mem && bytes >= ICON_STORE_BYTES(1)) {
        const size_t n = bytes / ICON_BYTES - 1;
        slot_mem = mem;
        slot_count = (uint8_t)(n > ICON_SLOTS_MAX ? ICON_SLOTS_MAX : n);
    }
    pin_count = 0;
    icon_reset();
}

uint8_t icon_slots(void) { return slot_count; }

void icon_store_on_evict(void (*cb)(const char* key)) { evict_cb = cb; }

void icon_reset(void) {
    for (int i = 0; i < ICON_SLOTS_MAX; i++) {
        if (slots[i].key[0] && evict_cb) evict_cb(slots[i].key);
        slots[i] = {};
    }
    asm_active = false;
    asked_count = 0;
    use_tick = 0;
}

// Keep the assembled icon under its key: its own slot, an empty one, or the
// least recently used one that isn't on screen.
static bool store(const char* key) {
    int at = find_slot(key);
    if (at < 0) {
        for (int i = 0; i < slot_count && at < 0; i++)
            if (!slots[i].key[0]) at = i;
    }
    if (at < 0) {
        for (int i = 0; i < slot_count; i++) {
            if (pinned(slots[i].key)) continue;
            if (at < 0 || slots[i].used < slots[at].used) at = i;
        }
        if (at < 0) return false;   // every slot is on screen
        if (evict_cb) evict_cb(slots[at].key);
    }
    memcpy(slot_data(at), asm_buf(), ICON_BYTES);
    copy_key(slots[at].key, key);
    slots[at].used = ++use_tick;
    return true;
}

bool icon_chunk(const char* json) {
    if (!json || slot_count == 0) return false;
    JsonDocument parsed;   // not named doc (keys_match_firmware_parser)
    if (deserializeJson(parsed, json) || !parsed["ic"].is<const char*>()) return false;
    const char* key = parsed["ic"];
    const int n = parsed["n"] | -1, of = parsed["of"] | -1;
    const char* data = parsed["d"] | "";
    bool hex = strlen(key) == ICON_KEY_MAX;
    for (const char* k = key; hex && *k; k++)
        hex = (*k >= '0' && *k <= '9') || (*k >= 'a' && *k <= 'f') || (*k >= 'A' && *k <= 'F');
    if (!hex || n < 0 || of < 1 || of > ICON_CHUNKS_MAX || n >= of) {
        asm_active = false;
        return false;
    }
    if (n == 0) {
        asm_active = true;
        copy_key(asm_key, key);
        asm_next = 0;
        asm_of = of;
        asm_off = 0;
    } else if (!asm_active || strncmp(asm_key, key, ICON_KEY_MAX) || n != asm_next || of != asm_of) {
        asm_active = false;
        return false;
    }
    const size_t got = b64_decode(data, asm_buf() + asm_off, ICON_BYTES - asm_off);
    if (got == 0) {
        asm_active = false;
        return false;
    }
    asm_off += got;
    asm_next++;
    if (asm_next < asm_of) return false;
    asm_active = false;
    return asm_off == ICON_BYTES && store(asm_key);
}

const uint8_t* icon_get(const char* key) {
    const int i = find_slot(key);
    if (i < 0) return nullptr;
    slots[i].used = ++use_tick;
    return slot_data(i);
}

void icon_pin(const char* const* keys, uint8_t n) {
    pin_count = 0;
    for (uint8_t i = 0; keys && i < n && pin_count < ICON_PINS_MAX; i++)
        if (keys[i] && keys[i][0]) copy_key(pins[pin_count++], keys[i]);
}

bool icon_missing(const char* key, uint32_t now_ms) {
    if (!key || !key[0] || slot_count == 0 || find_slot(key) >= 0) return false;
    int at = -1;
    for (int i = 0; i < asked_count; i++)
        if (!strncmp(asked[i].key, key, ICON_KEY_MAX)) at = i;
    if (at >= 0) {
        if ((uint32_t)(now_ms - asked[at].at_ms) < ICON_ASK_MS) return false;
    } else if (asked_count < ICON_ASKED_MAX) {
        at = asked_count++;
    } else {
        at = 0;   // the oldest ask
        for (int i = 1; i < asked_count; i++)
            if ((uint32_t)(now_ms - asked[i].at_ms) > (uint32_t)(now_ms - asked[at].at_ms)) at = i;
    }
    copy_key(asked[at].key, key);
    asked[at].at_ms = now_ms;
    return true;
}

static int b64_value(char c) {
    if (c >= 'A' && c <= 'Z') return c - 'A';
    if (c >= 'a' && c <= 'z') return c - 'a' + 26;
    if (c >= '0' && c <= '9') return c - '0' + 52;
    if (c == '+') return 62;
    if (c == '/') return 63;
    return -1;
}

size_t b64_decode(const char* in, uint8_t* out, size_t cap) {
    if (!in) return 0;
    size_t len = strlen(in), pad = 0;
    while (len > 0 && in[len - 1] == '=' && pad < 2) { len--; pad++; }
    if (len == 0 || len % 4 == 1) return 0;
    if (pad && (len + pad) % 4) return 0;
    const size_t bytes = len / 4 * 3 + (len % 4 ? len % 4 - 1 : 0);
    if (bytes > cap) return 0;
    uint32_t acc = 0;
    int bits = 0;
    size_t o = 0;
    for (size_t i = 0; i < len; i++) {
        const int v = b64_value(in[i]);
        if (v < 0) return 0;   // a stray character, or '=' before the end
        acc = (acc << 6) | (uint32_t)v;
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out[o++] = (uint8_t)(acc >> bits);
            acc &= (1u << bits) - 1;
        }
    }
    return o;
}
