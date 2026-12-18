#include "wifi_link.h"
#include <Arduino.h>
#ifdef ARDUINO_ARCH_ESP32
#include <Preferences.h>
#include <WiFi.h>
#endif

// Telemetry probes on standby transports never take over from a payload.
static int used=0, saved=0;
static bool cable=false;
static uint32_t poll_at=0;
using CableEvent = char[501];
#ifdef ARDUINO_ARCH_ESP32
static CableEvent* events;
#else
static CableEvent storage[6];
static CableEvent* events = storage;
#endif
static unsigned queued=0;
int wifi_strength(){
#ifdef ARDUINO_ARCH_ESP32
    if (wifi_online()) return WiFi.RSSI();
#endif
    return 0;
}
void transport_start(){
#ifdef ARDUINO_ARCH_ESP32
    if (!events) events = static_cast<CableEvent*>(ps_calloc(6, sizeof(CableEvent)));
    Preferences p;
    if (p.begin("mini",true)) { saved=p.getUChar("last-link",0); p.end(); }
#endif
}
int saved_link(){return *wifi_network() ? 2 : saved;}
// Keep the status icon steady through brief handovers. Events and receipts
// always use the actual link, including while the station is rejoining.
int displayed_link() {
    static uint32_t last_wifi = 0;
    const int route = active_link();
    if (!*wifi_network()) return route;
    if (wifi_online()) last_wifi = millis();
    if (route && uint32_t(millis() - last_wifi) < 5000) return 2;
    return route;
}
bool cable_online(){
    if (cable && uint32_t(millis()-poll_at)>=4500){cable=false;queued=0;}
    return cable;
}
int active_link(){
    if (used==3 && cable_online()) return 3;
    if (used==2 && wifi_online()) return 2;
    if (used==1 && ble_get_state()==BLE_STATE_CONNECTED) return 1;
    return wifi_online()?2:cable_online()?3:ble_get_state()==BLE_STATE_CONNECTED?1:0;
}
bool cable_event(const char* json){
    if (!events || !cable_online() || !json || strlen(json)>500 || queued>=6) return false;
    strcpy(events[queued++],json);
    return true;
}
void cable_poll(bool ok){
    if (!cable_online()) Serial.printf("[%lu ms] USB: first request, board id verified\n",millis());
    poll_at=millis(); cable=true;
    char page[430];
    const char* event = queued ? events[0] : ok && wifi_scan_page(page, sizeof(page)) ? page : "null";
    Serial.printf("{\"usb\":true,\"ok\":%s,\"event\":%s}\n",ok?"true":"false",event);
    if(queued){ --queued; memmove(events,events+1,queued*sizeof(events[0])); }
}
void transport_reply(int src,const char* json){
    const bool ok=!strstr(json,"\"err\"");
    if (ok && used!=src) {
        used=src;
        Serial.printf("[%lu ms] %s: first payload\n",millis(),src==3?"USB":src==2?"Wi-Fi":"BLE");
        if (src!=saved && !*wifi_network()) {
            saved=src;
#ifdef ARDUINO_ARCH_ESP32
            Preferences p;
            if (p.begin("mini",false)){p.putUChar("last-link",src);p.end();}
#endif
        }
    }
    if (src==3) cable_poll(ok);
    else if (src==2) wifi_send(json);
    else ble_send_json(json);
}
