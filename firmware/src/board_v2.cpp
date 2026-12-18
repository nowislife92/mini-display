#include "board_v2.h"
#include "night.h"   // BRIGHT_LEVELS

#include <ArduinoJson.h>
#include <string.h>

// Printable ASCII only, cut at max bytes; anything else becomes '?'.
static void copy_ascii(char* dst, const char* src, size_t max) {
    size_t i = 0;
    for (; src && src[i] && i < max; i++) {
        const unsigned char c = (unsigned char)src[i];
        dst[i] = (c >= 0x20 && c < 0x7F) ? (char)c : '?';
    }
    dst[i] = '\0';
}

static int hex_digit(char c);

// Exactly `len` hex digits.
static bool is_hex(const char* s, size_t len) {
    if (!s || strlen(s) != len) return false;
    for (size_t i = 0; i < len; i++)
        if (hex_digit(s[i]) < 0) return false;
    return true;
}

static int hex_digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

// Six hex digits, or the neutral grey.
static uint32_t parse_rgb(const char* s) {
    if (!s || strlen(s) != 6) return 0x555555;
    uint32_t v = 0;
    for (int i = 0; i < 6; i++) {
        const int d = hex_digit(s[i]);
        if (d < 0) return 0x555555;
        v = (v << 4) | (uint32_t)d;
    }
    return v;
}

// Not named doc: the app's keys_match_firmware_parser test reads the usage
// payload's keys from every variable named doc.
static bool parse_object(const char* json, JsonDocument& parsed) {
    if (!json) return false;
    if (deserializeJson(parsed, json)) return false;
    return parsed.is<JsonObjectConst>();
}

WriteKind v2_classify(const char* json) {
    if (!json) return W_NONE;
    // Most writes are usage payloads: turn them away before decoding.
    static const char* const KEYS[] = { "\"wc\"", "\"dk\"", "\"ic\"", "\"nc\"", "\"br\"", "\"ma\"", "\"md\"", "\"wifi\"", "\"factory\"" };
    bool any = false;
    for (const char* k : KEYS) any = any || strstr(json, k);
    if (!any) return W_NONE;
    JsonDocument parsed;
    if (!parse_object(json, parsed)) return W_NONE;
    JsonObjectConst o = parsed.as<JsonObjectConst>();
    if (!o["factory"].isNull()) return W_FACTORY;
    if (!o["wifi"].isNull()) return W_WIFI;
    if (!o["md"].isNull()) return W_MINI;
    if (o["wc"].is<JsonObjectConst>()) return W_CHATS;
    if (o["dk"].is<const char*>())     return W_DESK;
    if (o["ic"].is<const char*>())     return W_ICON;
    if (o["nc"].is<JsonObjectConst>()) return W_NIGHT;
    if (o["br"].is<JsonObjectConst>()) return W_BRIGHT;
    if (o["ma"].is<JsonArrayConst>())  return W_LIST;
    return W_NONE;
}

static const char* str_at(JsonArrayConst a, size_t i) {
    JsonVariantConst v = a[i];
    return v.is<const char*>() ? v.as<const char*>() : "";
}

bool chats_parse(const char* json, ChatList* out) {
    if (!json || !strstr(json, "\"wc\"")) return false;
    JsonDocument parsed;
    if (!parse_object(json, parsed)) return false;
    JsonObjectConst wc = parsed["wc"];
    if (wc.isNull()) return false;
    JsonVariantConst arr = wc["c"];
    if (!arr.is<JsonArrayConst>()) return false;
    ChatList l = {};
    const int rev = wc["r"] | 0, total = wc["n"] | 0;
    l.rev = (uint16_t)(rev < 0 ? 0 : (rev > 65535 ? 65535 : rev));
    l.ding = (wc["d"] | 0) == 1;
    for (JsonVariantConst e : arr.as<JsonArrayConst>()) {
        if (l.n >= CHAT_MAX) break;
        if (!e.is<JsonArrayConst>()) continue;
        JsonArrayConst t = e.as<JsonArrayConst>();
        // A card needs its episode id: hiding and the re-arm go by it.
        if (!is_hex(str_at(t, 0), CHAT_ID_LEN)) continue;
        Chat& c = l.c[l.n++];
        copy_ascii(c.id, str_at(t, 0), CHAT_ID_LEN);
        copy_ascii(c.proj, str_at(t, 1), CHAT_PROJ_MAX);
        copy_ascii(c.ws, str_at(t, 2), CHAT_WS_MAX);
        copy_ascii(c.title, str_at(t, 3), CHAT_TITLE_MAX);
        if (is_hex(str_at(t, 4), ICON_KEY_LEN)) copy_ascii(c.icon, str_at(t, 4), ICON_KEY_LEN);
        copy_ascii(c.badge, str_at(t, 5), 2);
        c.badge_rgb = parse_rgb(str_at(t, 6));
    }
    l.total = (uint8_t)(total < l.n ? l.n : (total > 255 ? 255 : total));
    *out = l;
    return true;
}

bool chats_fresh(const ChatList* l, uint32_t now_ms) {
    if (!l || l->n == 0) return false;
    return (uint32_t)(now_ms - l->heard_ms) <= CHAT_TTL_MS;
}

bool desk_parse(const char* json, DeskState* out) {
    if (!json || !strstr(json, "\"dk\"")) return false;
    JsonDocument parsed;
    if (!parse_object(json, parsed)) return false;
    JsonVariantConst v = parsed["dk"];
    if (!v.is<const char*>()) return false;
    DeskState d = {};
    const char* s = v.as<const char*>();
    if (!strcmp(s, "here") || !strcmp(s, "phone") || !strcmp(s, "away")) strcpy(d.state, s);
    d.pending = (parsed["p"] | 0) == 1;
    d.failed  = (parsed["f"] | 0) == 1;
    *out = d;
    return true;
}

bool night_parse(const char* json, NightCmd* out) {
    if (!json || !strstr(json, "\"nc\"")) return false;
    JsonDocument parsed;
    if (!parse_object(json, parsed)) return false;
    JsonObjectConst nc = parsed["nc"];
    if (nc.isNull()) return false;
    NightCmd n = {};
    n.on = (nc["on"] | 0) == 1;
    if (n.on && !nc["t"].is<int64_t>()) return false;
    n.epoch = nc["t"] | (int64_t)0;
    const int z = nc["z"] | 0;
    n.utc_off_min = (int16_t)(z < -840 ? -840 : (z > 840 ? 840 : z));
    const int f = nc["f"] | 12;
    n.fmt = (uint8_t)(f == 24 ? 24 : 12);
    const int s = nc["s"] | 0;
    n.style = (uint8_t)(s >= 0 && s <= 2 ? s : 0);
    n.quiet_signals = (nc["q"] | 0) == 1;
    const auto hours = nc["hours"];
    if (!hours.isUnbound()) {
        if (!hours.is<JsonArrayConst>() || hours.size() != 2 ||
            !hours[0].is<uint16_t>() || !hours[1].is<uint16_t>()) return false;
        n.from = hours[0].as<uint16_t>();
        n.to = hours[1].as<uint16_t>();
        n.has_hours = 1;
        if (!n.prefs().valid()) return false;
    }
    *out = n;
    return true;
}

static int8_t level_or_absent(JsonVariantConst v) {
    if (!v.is<int>()) return -1;
    const int n = v.as<int>();
    return (int8_t)(n >= 0 && n < BRIGHT_LEVELS ? n : -1);
}

bool bright_parse(const char* json, int8_t* day, int8_t* night, int8_t* mode, int8_t* mac, uint32_t* ack) {
    if (!json || !strstr(json, "\"br\"")) return false;
    JsonDocument parsed;
    if (!parse_object(json, parsed)) return false;
    JsonObjectConst br = parsed["br"];
    if (br.isNull()) return false;
    if (mode) {
        int m = br["mode"] | 2;
        *mode = m >= 0 && m <= 2 ? m : 2;
    }
    if (ack) *ack = br["ack"] | uint32_t(0);
    if (mac) *mac = level_or_absent(br["mac"]);
    *day = level_or_absent(br["d"]);
    *night = level_or_absent(br["n"]);
    return true;
}
