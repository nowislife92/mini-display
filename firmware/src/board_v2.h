#pragma once
// Board v2 writes from the app (docs/protocol.md "Board v2"): waiting Orca
// chats (`wc`), Desk Status (`dk`), the night clock (`nc`) and brightness
// levels (`br`); icons (`ic`) are icon_store.h's. Each is a write of its own,
// routed before the usage parser by its top-level key. Pure: no LVGL, no
// Arduino, tested natively (test_board_v2).
#include <stdint.h>

#define CHAT_MAX 4
#define CHAT_TTL_MS 90000UL     // no `wc` for this long: the chats go
#define CHAT_ID_LEN 8
#define CHAT_PROJ_MAX 16
#define CHAT_WS_MAX 12
#define CHAT_TITLE_MAX 28
#define ICON_KEY_LEN 6

// One waiting chat. `ws` is empty when it's the project's own name; `icon`
// is empty when the project has none (the badge shows instead).
struct Chat {
    char     id[CHAT_ID_LEN + 1];         // the waiting episode, 8 hex
    char     proj[CHAT_PROJ_MAX + 1];
    char     ws[CHAT_WS_MAX + 1];
    char     title[CHAT_TITLE_MAX + 1];
    char     icon[ICON_KEY_LEN + 1];
    char     badge[3];                    // initials
    uint32_t badge_rgb;                   // 0xRRGGBB
};

struct ChatList {
    uint16_t rev;        // the app's revision
    uint8_t  total;      // all waiting, including those not sent
    uint8_t  n;          // entries in c
    bool     ding;       // a new waiting episode began: chime once
    uint32_t heard_ms;   // when this list arrived (the caller stamps it)
    Chat     c[CHAT_MAX];
};

// Stored in one NVS byte. Unset or invalid values are first-boot defaults.
struct DisplayChoices {
    bool used, knock, offline_clock;
    uint8_t sensitivity;
    uint8_t encode() const {
        // Zero in the new bits is Normal so existing saved choices still decode.
        const uint8_t level = sensitivity == 0 ? 8 : sensitivity == 2 ? 16 : 0;
        return uint8_t(0xA0 | level | (used ? 1 : 0) | (knock ? 2 : 0) | (offline_clock ? 4 : 0));
    }
    static DisplayChoices decode(uint8_t packed) {
        if ((packed & 0xE0) != 0xA0 || (packed & 24) == 24) return {false, true, true, 1};
        const uint8_t level = packed & 8 ? 0 : packed & 16 ? 2 : 1;
        return {bool(packed & 1), bool(packed & 2), bool(packed & 4), level};
    }
};

enum WriteKind : uint8_t { W_NONE, W_LIST, W_CHATS, W_DESK, W_ICON, W_NIGHT, W_BRIGHT, W_MINI, W_WIFI, W_FACTORY };

// Which write this is, by its top-level keys only (a key inside a string or
// a nested object doesn't count). W_NONE: not one of these (a usage payload,
// bad JSON). W_LIST is the v1 account list (multi_account.h).
WriteKind v2_classify(const char* json);

// `{"wc":{"r":7,"n":5,"d":1,"c":[[id,proj,ws,title,icon,badge,rgb],…]}}`.
// False (and *out untouched) unless it is one. Text is cut to the field
// sizes; anything outside printable ASCII becomes '?'. An entry without an
// 8-hex id is skipped; an icon key that isn't 6 hex reads as none.
// heard_ms is left 0: the caller stamps it when it keeps the list.
bool chats_parse(const char* json, ChatList* out);

// The chats still worth showing at now_ms: false once CHAT_TTL_MS has passed
// since heard_ms (safe across the millis() wrap).
bool chats_fresh(const ChatList* l, uint32_t now_ms);

// Desk Status: "here", "phone", "away", or "" (unknown: no pill).
struct DeskState {
    char state[6];
    bool pending;   // asked for, not confirmed yet
    bool failed;    // the last request failed: "unavailable"
};
// `{"dk":"phone","p":1,"f":1}`. An unknown word reads as "".
bool desk_parse(const char* json, DeskState* out);

// `{"nc":{"on":1,"t":epoch,"z":utc_offset_min,"f":12,"s":0,"q":1}}`.
// With on, `t` is required (it seeds the clock when no usage came yet).
// Only stable preferences are stored. No epoch, countdown or lock state.
struct ClockPreferences {
    uint16_t from = 0, to = 0;  // local minutes since midnight
    uint8_t fmt = 24, signals = 1, has_hours = 0;

    bool valid() const {
        return from < 1440 && to < 1440 && (fmt == 12 || fmt == 24) &&
               signals <= 1 && has_hours <= 1;
    }
    bool quiet(int minute) const {
        if (!has_hours || minute < 0 || minute >= 1440) return false;
        return from <= to ? minute >= from && minute < to : minute >= from || minute < to;
    }
    bool operator==(const ClockPreferences& rhs) const {
        return fmt == rhs.fmt && signals == rhs.signals &&
               from == rhs.from && to == rhs.to && has_hours == rhs.has_hours;
    }
};
struct NightCmd {
    bool    on;
    int64_t epoch;          // UTC seconds when sent
    int16_t utc_off_min;
    uint8_t fmt;            // 12 or 24
    uint8_t style;          // 0 Sans, 1 Serif, 2 Warm
    bool    quiet_signals;
    ClockPreferences prefs() const {
        return {from, to, fmt, uint8_t(quiet_signals), has_hours};
    }
    uint16_t from, to;
    uint8_t has_hours;
};
bool night_parse(const char* json, NightCmd* out);

// `{"br":{"d":2,"n":0}}`: level indexes 0..9; -1 = absent or out of range.
bool bright_parse(const char* json, int8_t* day, int8_t* night, int8_t* mode=nullptr, int8_t* mac=nullptr, uint32_t* ack=nullptr);
