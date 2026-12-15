#pragma once
// The multi-account list (`{"ma":[…]}`, a list-only write from the app; see
// docs/protocol.md "Account list"): parsed here, kept for MA_TTL_MS, drawn by
// ui_multi.cpp as one compact card per account. Pure: no LVGL, no Arduino,
// so it is tested natively (test_multi_account).
#include <stdint.h>

#define MA_MAX 4
#define MA_LABEL_MAX 12
#define MA_TTL_MS 300000UL   // no list for this long: back to the stock screen

// One account's card. -1 = unknown or absent for every number.
struct AccountEntry {
    char    label[MA_LABEL_MAX + 1];
    int16_t weekly_pct;
    int16_t weekly_reset_mins;
    int16_t fable_pct;
    int16_t session_pct;
    int16_t session_reset_mins;
    int16_t expected_pct;   // where the weekly bar should be by now (the pace tick)
    int16_t out_mins;       // minutes until the week runs out before its reset; 0 = limit reached; -1 on pace / unknown
    bool    codex;
    bool    in_use;
    bool    stale;
};

struct AccountList {
    uint8_t      n;
    AccountEntry e[MA_MAX];
};

// True iff `json` is an object whose top-level "ma" is an array; then *out
// holds up to MA_MAX entries (later ones are ignored). Anything else (a
// usage payload, bad JSON) is false and leaves *out alone.
bool account_list_parse(const char* json, AccountList* out);

// Whether `json` is a list write (account_list_parse would take it).
bool account_list_is_list(const char* json);

// Keep `l` as the live list, stamped at now_ms.
void account_list_set(const AccountList* l, uint32_t now_ms);

// Drop the live list (disconnect).
void account_list_clear(void);

// The live list, or NULL when there is none or it is older than MA_TTL_MS.
// Safe across the millis() wrap.
const AccountList* account_list_live(uint32_t now_ms);
