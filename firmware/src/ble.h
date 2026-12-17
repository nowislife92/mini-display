#pragma once
#include <stddef.h>
#include <stdint.h>

enum ble_state_t {
    BLE_STATE_INIT,
    BLE_STATE_ADVERTISING,
    BLE_STATE_CONNECTED,
    BLE_STATE_DISCONNECTED,
};

void ble_init(void);
void ble_tick(void);
bool ble_has_owner();
ble_state_t ble_get_state(void);
const char* ble_get_mac_address(void);
void ble_clear_bonds(void);
void ble_print_status(void);   // serial `ble`: state, bonds, owner, peers
void ble_disconnect_all(void); // serial `disconnect`: drop every link
void ble_hold_advertising(void); // stop advertising until the restart (a finished update)
bool ble_has_data(void);
// The latest payload, copied for the caller; valid until the next call.
const char* ble_get_data(void);
// A firmware-update reply (ota_proto.h) on TX to `conn` (0xFFFF: every subscriber).
void ble_ota_reply(const uint8_t* data, size_t len, uint16_t conn);
// TX a small JSON object (board v2: desk, hide, night, br, need) to the
// owner alone: a subscriber over an encrypted link whose identity is the
// stored owner. False when the owner isn't there to take it.
bool ble_send_json(const char* json);
// INFO's `v2`: whether this board draws board v2 (set after ui_init; the
// app reads INFO on each connection).
void ble_set_board_v2(bool on);
void ble_request_refresh(void);

void ble_set_battery_level(int pct);
