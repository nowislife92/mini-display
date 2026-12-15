#include "multi_account.h"

#include <ArduinoJson.h>
#include <string.h>

static AccountList live_list;
static bool        has_live = false;
static uint32_t    live_at_ms = 0;

// A number field, or -1 when absent or not a number.
static int16_t num(JsonObjectConst e, const char* key) {
    JsonVariantConst v = e[key];
    if (!v.is<int>()) return -1;
    const int n = v.as<int>();
    return n < -1 ? -1 : (n > 32767 ? 32767 : (int16_t)n);
}

static void copy_label(char* dst, const char* src) {
    size_t i = 0;
    for (; src && src[i] && i < MA_LABEL_MAX; i++) {
        const unsigned char c = (unsigned char)src[i];
        dst[i] = (c >= 0x20 && c < 0x7F) ? (char)c : '?';
    }
    dst[i] = '\0';
}

bool account_list_parse(const char* json, AccountList* out) {
    // Most writes are usage payloads: turn them away before decoding.
    if (!json || !strstr(json, "\"ma\"")) return false;
    // Not named doc: the app's keys_match_firmware_parser test
    // reads the usage payload's keys from every variable named doc.
    JsonDocument parsed;
    if (!json || deserializeJson(parsed, json)) return false;
    JsonVariantConst arr = parsed["ma"];
    if (!arr.is<JsonArrayConst>()) return false;
    AccountList l = {};
    for (JsonObjectConst e : arr.as<JsonArrayConst>()) {
        if (l.n >= MA_MAX) break;
        AccountEntry& a = l.e[l.n++];
        copy_label(a.label, e["n"] | "");
        a.weekly_pct         = num(e, "w");
        a.weekly_reset_mins  = num(e, "wr");
        a.fable_pct          = num(e, "wf");
        a.session_pct        = num(e, "s");
        a.session_reset_mins = num(e, "sr");
        a.expected_pct       = num(e, "e");
        a.out_mins           = num(e, "o");
        a.codex  = (e["cx"] | 0) == 1;
        a.in_use = (e["u"] | 0) == 1;
        a.stale  = (e["st"] | 0) == 1;
    }
    *out = l;
    return true;
}

bool account_list_is_list(const char* json) {
    AccountList scratch;
    return account_list_parse(json, &scratch);
}

void account_list_set(const AccountList* l, uint32_t now_ms) {
    // An empty list ({"ma":[]}) is the app saying it stopped sending one:
    // the screen goes back to the usage cards now, not in five minutes.
    if (l->n == 0) {
        has_live = false;
        return;
    }
    live_list = *l;
    has_live = true;
    live_at_ms = now_ms;
}

void account_list_clear(void) { has_live = false; }

const AccountList* account_list_live(uint32_t now_ms) {
    if (!has_live) return nullptr;
    if ((uint32_t)(now_ms - live_at_ms) > MA_TTL_MS) return nullptr;
    return &live_list;
}
