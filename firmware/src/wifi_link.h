#pragma once
#include "ble.h"
#ifdef MINI_WIFI
void wifi_check();
void wifi_start();
void wifi_tick();
const char* wifi_network();
bool wifi_online();
bool wifi_clock_valid();
bool wifi_provision(const char* json, bool usb = false);
bool wifi_scan_page(char* out, size_t capacity);
void wifi_forget();
const char* wifi_take();
bool wifi_send(const char* json);
uint32_t wifi_owner();
bool wifi_busy();
// The network or its key was last set over Bluetooth, where anyone in range
// may have paired: the next update over Wi-Fi needs a tap on the board.
bool wifi_needs_tap();
bool wifi_set_needs_tap(bool on);
bool wifi_send_to(uint32_t peer, const char* json);
bool ble_provision_allowed();
#else
inline void wifi_check() {}
inline void wifi_start() {}
inline void wifi_tick() {}
// Simulator-only link fixture for the connection label and icon.
#include <stdlib.h>
inline const char* wifi_network() {
    const auto* name = getenv("SIM_WIFI_NAME");
    return name ? name : "";
}
inline bool wifi_online() { return *wifi_network() != 0; }
inline bool wifi_clock_valid() {
    return false;
}
inline bool wifi_scan_page(char*, size_t) { return false; }
inline bool wifi_provision(const char*, bool = false) {
    return false;
}
inline void wifi_forget() {}
inline const char* wifi_take() {
    return nullptr;
}
inline uint32_t wifi_owner() { return 0; }
inline bool wifi_busy() { return false; }
inline bool wifi_needs_tap() { return false; }
inline bool wifi_set_needs_tap(bool) { return true; }
inline bool wifi_send_to(uint32_t, const char*) { return false; }
inline bool wifi_send(const char*) {
    return false;
}
inline bool ble_provision_allowed() {
    return false;
}
#endif
bool cable_online();
bool cable_event(const char* json);
int active_link();
int displayed_link();
int saved_link();
void transport_start();
void cable_poll(bool ok);
void transport_reply(int source,const char* json);
int wifi_strength();
inline ble_state_t link_state() {
    return cable_online() || wifi_online() ? BLE_STATE_CONNECTED : ble_get_state();
}
inline bool link_send_json(const char* s) {
    if (active_link()==3 && cable_event(s)) return true;
    return active_link()==2 ? wifi_send(s) : ble_send_json(s);
}
