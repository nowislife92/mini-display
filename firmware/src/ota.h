#pragma once
// Both transports use ota_proto.h and the same inactive slot. The loop
// alone touches flash. Bluetooth requires a local confirmation. Wi-Fi
// requires an authenticated owner session and explicit Mac confirmation.
//
// A new image boots once in "pending" state. It is confirmed once the owner's
// computer sends a valid usage payload on the original transport. A
// missing receipt or reset before then rolls the new image back.
// Boards without a second app slot (the 4 MB ones) report a slot size of 0
// and refuse an update.
#include <stddef.h>
#include <stdint.h>

void ota_init(void);           // setup(): the slot sizes, and whether this image awaits confirmation
uint32_t ota_slot_size(void);  // bytes an update may take; 0 = USB only
bool ota_active(void);         // an update is under way (its screen is up)
void ota_tick(void);           // loop()
bool ota_pending();
uint32_t ota_running();
bool ota_wifi_receiving(uint32_t peer);
void ota_on_payload(int source);     // loop(): a payload from the app parsed fine
// loop(): a button press while the question is up. Two in quick succession
// allow the update; once the question has settled every press goes to it and
// does nothing else (true: used up). A press in its first second is left alone.
bool ota_button_press(void);
// The serial `ota_allow` command: allows the waiting update at once.
bool ota_allow(void);

// From the NimBLE host task.
void ota_on_frame(const uint8_t* data, size_t len, uint16_t conn, uint16_t mtu, uint32_t peer = 0);
void ota_on_disconnect(uint16_t conn);
void ota_on_owner_link(void);  // the owner's computer is connected and encrypted
