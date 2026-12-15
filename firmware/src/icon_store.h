#pragma once
// Project icons for the chat cards (`{"ic":key,"n":i,"of":N,"d":base64}`):
// 36x36 RGB565A8, sent in chunks, kept by key in a few fixed slots. Pure: the
// memory comes from the caller (PSRAM on the board, malloc in the tests), so
// no icon buffer is allocated here (a chunk's JSON is decoded on the heap,
// as every write is). Tested natively (test_board_v2).
#include <stddef.h>
#include <stdint.h>

#define ICON_SIDE 36
#define ICON_KEY_MAX 6
#define ICON_BYTES (ICON_SIDE * ICON_SIDE * 3)   // RGB565 plane, then the alpha plane
#define ICON_SLOTS_MAX 8
#define ICON_ASK_MS 30000UL                       // ask again for a missing key after this

// The bytes icon_store_init needs for `slots` slots and the assembly buffer.
#define ICON_STORE_BYTES(slots) ((size_t)((slots) + 1) * ICON_BYTES)

// Hand the store its memory: `bytes` holds up to ICON_SLOTS_MAX slots plus one
// assembly buffer. NULL or too small: no slots, and every chat shows its
// initials. Drops whatever was held.
void icon_store_init(uint8_t* mem, size_t bytes);

// How many slots the store has (0 without memory).
uint8_t icon_slots(void);

// Called with a key just before its slot is reused, so nothing still draws
// from it (the UI drops its image source).
void icon_store_on_evict(void (*cb)(const char* key));

// One chunk. Chunks come in order from n = 0; n = 0 starts over (dropping a
// partial icon), anything out of order drops the partial one. True when this
// chunk completed an icon, which is then held under its key.
bool icon_chunk(const char* json);

// The icon's ICON_BYTES, or NULL when it isn't held.
const uint8_t* icon_get(const char* key);

// These keys are on screen: never evict them (replaces the previous set).
void icon_pin(const char* const* keys, uint8_t n);

// True when a chat on screen needs `key` and the board should ask the app
// for it ({"need":key}): it isn't held, and it wasn't asked for within
// ICON_ASK_MS. Empty keys are never missing.
bool icon_missing(const char* key, uint32_t now_ms);

// Drop every icon (telling the evict callback about each one held), the
// partial one and the ask history (disconnect).
void icon_reset(void);

// Standard base64 into out (no line breaks; '=' padding optional). Returns
// the bytes written, 0 on bad input or when it doesn't fit in cap.
size_t b64_decode(const char* in, uint8_t* out, size_t cap);
