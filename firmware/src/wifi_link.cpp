// Setup enters over bonded BLE or an ID-checked cable. The HTTP server owns
// each connection's keys and counters. It never touches LVGL or board state.
#ifdef MINI_WIFI
#include "factory_gate.h"
#include "wifi_link.h"
#include "ota.h"
#include "ota_proto.h"
#include <Arduino.h>
#include <ArduinoJson.h>
#include <WiFi.h>
#include <Preferences.h>
#include <esp_netif.h>
#include <esp_wifi.h>
#include <lwip/tcpip.h>
#include <lwip/etharp.h>
#include <ESPmDNS.h>
#include <esp_http_server.h>
#include <esp_random.h>
#include <mbedtls/platform_util.h>
#include "mini_crypto.h"
#include <atomic>
#include <mutex>
#include <lwip/sockets.h>
#include <nvs.h>
#include <esp_heap_caps.h>
#include <esp_err.h>
#include "ui_v2.h"
#include "hal/board_caps.h"

namespace {
struct Setup {
    char ssid[33], pass[65], tz[81];
    uint8_t key[32];
};
Setup cfg{};
httpd_handle_t server = nullptr;
struct Peer {
    uint8_t key[16];
    uint64_t in, out;
    int fd;
    uint32_t id;
    bool salted, verified;
};
struct Message {
    uint32_t id;
    char data[501];
};
QueueHandle_t inbox = nullptr;
std::atomic<uint32_t> owner{0}, heard{0}, processed{0};
uint32_t serial = 0;
int active_fd = -1;
bool waiting = false, listening = false, clock_set = false;
uint32_t began;
std::atomic<uint8_t> failure{0};
std::atomic<bool> lost_ip{false};
uint32_t current_ip() { return uint32_t(WiFi.localIP()); }
struct JoinHint {
    char ssid[33];
    uint8_t bssid[6];
    uint8_t channel;
    uint32_t ip;
};
JoinHint hint{};
bool fast_join=false;
void remember_ap() {
    if (!WiFi.BSSID()) return;
    JoinHint next{};
    strlcpy(next.ssid,cfg.ssid,sizeof(next.ssid));
    memcpy(next.bssid,WiFi.BSSID(),6);
    next.channel=WiFi.channel();
    next.ip=current_ip();
    if (!memcmp(&hint,&next,sizeof(hint))) return;
    Preferences p;
    if (p.begin("mini",false)) {
        p.putBytes("ap",&next,sizeof(next)); p.end();
        hint=next;
    }
}
// Bring up Bonjour while there is still a contiguous internal task stack.
// Publish the service only after its HTTP listener is ready.
bool mdns_ready = false;
bool prepare_bonjour() {
    if (mdns_ready) return true;
    char host[36];
    snprintf(host, sizeof(host), "mini-display-%012llx", (unsigned long long)ESP.getEfuseMac());
    const auto room = heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT);
    mdns_ready = MDNS.begin(host);
    Serial.printf("[%lu ms] Bonjour %s, internal block before start=%u\n", millis(),
                  mdns_ready ? "ready" : "unavailable", unsigned(room));
    return mdns_ready;
}
void stop_bonjour() {
    if (mdns_ready) MDNS.end();
    mdns_ready = false;
}

uint32_t joined_ms = 0;
int sleep_request = -1;
void radio_sleep(bool save) {
    if (sleep_request == int(save)) return;
    sleep_request = int(save);
    const esp_err_t result = esp_wifi_set_ps(save ? WIFI_PS_MIN_MODEM : WIFI_PS_NONE);
    wifi_ps_type_t actual = WIFI_PS_MAX_MODEM;
    const bool read_ok = esp_wifi_get_ps(&actual) == ESP_OK;
    Serial.printf("[%lu ms] Wi-Fi PS=%s requested=%s result=%s\n", millis(),
                  !read_ok ? "unknown" : actual == WIFI_PS_NONE ? "off" : "on",
                  save ? "on" : "off", esp_err_to_name(result));
}
// This callback runs on the TCP/IP thread. Look up the current interface
// rather than retaining a pointer past a disconnect or a profile change.
void announce_address(void* index) {
    auto* sta = netif_get_by_index(uint8_t(reinterpret_cast<uintptr_t>(index)));
    if (!sta || !netif_is_up(sta) || !netif_is_link_up(sta) || ip4_addr_isany_val(*netif_ip4_addr(sta))) return;
    const auto rc = etharp_gratuitous(sta);
    Serial.printf("[%lu ms] Wi-Fi gratuitous ARP result=%d\n", millis(), int(rc));
}

void log_join() {
    joined_ms = millis();
    sleep_request = -1;
    radio_sleep(false);
    if (auto* net = esp_netif_get_handle_from_ifkey("WIFI_STA_DEF")) {
        esp_netif_dhcp_status_t status{};
        const bool known = esp_netif_dhcpc_get_status(net, &status) == ESP_OK;
        const int index = esp_netif_get_netif_impl_index(net);
        const auto rc = index > 0 ? tcpip_callback(announce_address, reinterpret_cast<void*>(uintptr_t(index))) : ERR_IF;
        Serial.printf("[%lu ms] Wi-Fi DHCP=%s ARP queue=%d\n", millis(),
                      !known ? "unknown" : status == ESP_NETIF_DHCP_STARTED ? "started" : "stopped", int(rc));
    }
    Serial.printf("[%lu ms] Wi-Fi joined %s channel=%d RSSI=%d IP=%s\n", millis(), cfg.ssid, WiFi.channel(), int(WiFi.RSSI()),
                  WiFi.localIP().toString().c_str());
}

void release(void* ctx) {
    auto* p = static_cast<Peer*>(ctx);
    if (owner == p->id) {
        owner = 0;
        active_fd = -1;
    }
    mbedtls_platform_zeroize(p, sizeof(*p));
    free(p);
}
void nonce(uint8_t* iv, bool sending, uint64_t number) {
    memcpy(iv, sending ? "BRD1" : "MAC1", 4);
    for (int i = 11; i >= 4; --i) {
        iv[i] = uint8_t(number);
        number >>= 8;
    }
}
bool crypt_frame(Peer* p, bool sending, uint8_t* input, uint8_t* output, size_t n) {
    uint8_t iv[12];
    auto& count = sending ? p->out : p->in;
    if (count == UINT64_MAX) return false;
    nonce(iv, sending, count++);
    return aes128_gcm(sending, p->key, iv, input, n, output);
}
bool emit(Peer* p, const char* s) {
    size_t n = strlen(s);
    uint8_t sealed[516];
    if (n > 500 || !crypt_frame(p, true, (uint8_t*)s, sealed, n)) return false;
    httpd_ws_frame_t out{};
    out.type = HTTPD_WS_TYPE_BINARY;
    out.final = true;
    out.payload = sealed;
    out.len = n + 16;
    return httpd_ws_send_frame_async(server, p->fd, &out) == ESP_OK;
}
void transmit(void* arg) {
    auto* m = static_cast<Message*>(arg);
    if (owner == m->id && active_fd >= 0) {
        auto* p = static_cast<Peer*>(httpd_sess_get_ctx(server, active_fd));
        if (p && p->id == m->id && !emit(p, m->data)) httpd_sess_trigger_close(server, p->fd);
    }
    free(m);
}
// Sockets whose peer has not proved it holds the key yet.
constexpr int SOCKETS = 4;
struct Stranger {
    int fd = -1;
    uint32_t since = 0;
};
Stranger strangers[SOCKETS];
std::mutex strangers_lock;
void forget_stranger(int fd) {
    std::lock_guard<std::mutex> hold(strangers_lock);
    for (auto& s : strangers)
        if (s.fd == fd) s.fd = -1;
}
esp_err_t on_open(httpd_handle_t, int fd) {
    std::lock_guard<std::mutex> hold(strangers_lock);
    for (auto& s : strangers) {
        if (s.fd >= 0) continue;
        s = {fd, millis()};
        return ESP_OK;
    }
    return ESP_FAIL;
}
void on_close(httpd_handle_t, int fd) {
    forget_stranger(fd);
    close(fd);
}
// From the loop: the server's one task may be waiting on such a socket.
// Shutting it down ends that read, and the server then closes it.
void drop_strangers(uint32_t older_than) {
    std::lock_guard<std::mutex> hold(strangers_lock);
    for (auto& s : strangers)
        if (s.fd >= 0 && uint32_t(millis() - s.since) >= older_than) shutdown(s.fd, SHUT_RDWR);
}
esp_err_t websocket(httpd_req_t* req) {
    // A plain request. From ESP-IDF 6.0.1 the handshake itself never gets
    // here, so the first frame sets up the session.
    if (req->method == HTTP_GET) return ESP_FAIL;
    auto* p = static_cast<Peer*>(req->sess_ctx);
    if (!p) {
        p = static_cast<Peer*>(calloc(1, sizeof(Peer)));
        if (!p) return ESP_FAIL;
        p->fd = httpd_req_to_sockfd(req);
        do { p->id = ++serial; } while (!p->id);
        req->sess_ctx = p;
        req->free_ctx = release;
    }
    uint8_t raw[516];
    httpd_ws_frame_t frame{};
    if (httpd_ws_recv_frame(req, &frame, 0) != ESP_OK || !frame.final ||
        frame.type != HTTPD_WS_TYPE_BINARY || frame.len < 16)
        return ESP_FAIL;
    // Only DATA from the owner who started this update can exceed the
    // normal 500-byte plaintext cap. Keep both large buffers off the stack.
    if (frame.len > sizeof(raw)) {
        if (!p->verified || owner != p->id || !ota_wifi_receiving(p->id) ||
            frame.len > 16 + 1 + OTA_DATA_HEADER + OTA_WIFI_CHUNK)
            return ESP_FAIL;
        const size_t size = frame.len;
        auto* buf = static_cast<uint8_t*>(heap_caps_malloc(size * 2, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
        if (!buf) return ESP_FAIL;
        frame.payload = buf;
        auto* plain = buf + size;
        const bool ok = httpd_ws_recv_frame(req, &frame, size) == ESP_OK && frame.len == size &&
                        crypt_frame(p, false, buf, plain, size - 16) &&
                        plain[0] == OTA_WIFI_TAG && plain[1] == OTA_OP_DATA;
        if (ok) {
            heard = millis();
            ota_on_frame(plain + 1, size - 17, OTA_WIFI_CONN, OTA_WIFI_CHUNK, p->id);
        }
        heap_caps_free(buf);
        return ok ? ESP_OK : ESP_FAIL;
    }
    frame.payload = raw;
    if (httpd_ws_recv_frame(req, &frame, sizeof(raw)) != ESP_OK) return ESP_FAIL;
    if (!p->salted) {
        if (frame.len != 16) return ESP_FAIL;
        uint8_t salt[32];
        memcpy(salt, raw, 16);
        esp_fill_random(salt + 16, 16);
        const uint8_t label[] = "Mini Display v1";
        if (!hkdf_sha256_16(salt, 32, cfg.key, label, sizeof(label) - 1, p->key))
            return ESP_FAIL;
        Serial.printf("[%lu ms] Wi-Fi first byte\n",millis());
        p->salted = true;
        frame.payload = salt + 16;
        return httpd_ws_send_frame(req, &frame);
    }
    Message m{p->id, {}};
    if (frame.len <= 16 || !crypt_frame(p, false, raw, (uint8_t*)m.data, frame.len - 16)) {
        Serial.println("Wi-Fi: auth failed (invalid frame)");
        return ESP_FAIL;
    }
    if (uint8_t(m.data[0]) == OTA_WIFI_TAG) {
        if (!p->verified || owner != p->id || frame.len < 18) return ESP_FAIL;
        heard = millis();
        ota_on_frame((const uint8_t*)m.data + 1, frame.len - 17, OTA_WIFI_CONN, OTA_WIFI_CHUNK, p->id);
        return ESP_OK;
    }
    if (strlen(m.data) != frame.len - 16) return ESP_FAIL;
    if (!p->verified) {
        if (strcmp(m.data, "{\"hello\":1}") || !emit(p, "{\"ready\":1}")) {
            Serial.println("Wi-Fi: auth failed (owner handshake)");
            return ESP_FAIL;
        }
        Serial.printf("[%lu ms] Wi-Fi: owner connected\n",millis());
        if (active_fd >= 0 && active_fd != p->fd) httpd_sess_trigger_close(server, active_fd);
        active_fd = p->fd;
        p->verified = true;
        forget_stranger(p->fd);
        owner = p->id;
    } else {
        if (owner != p->id) return ESP_FAIL;
        if (xQueueSend(inbox, &m, 0) != pdTRUE) return ESP_FAIL;
    }
    return ESP_OK;
}
bool stop_server() {
    if (server) {
        drop_strangers(0);
        const auto err = httpd_stop(server);
        if (err != ESP_OK) {
            Serial.printf("Wi-Fi stop failed: %s\n", esp_err_to_name(err));
            return false; // Never overwrite a live handle with a second instance.
        }
        server = nullptr;
    }
    owner = 0;
    active_fd = -1;
    if (inbox) xQueueReset(inbox);
    if (mdns_ready && listening) mdns_service_remove("_minidisplay", "_tcp");
    listening = false;
    return true;
}
bool start_listener() {
    if (server && !stop_server()) return false;
    if (!inbox) inbox = xQueueCreate(3, sizeof(Message));
    if (!inbox) {
        Serial.println("Wi-Fi server failed: no queue memory");
        return false;
    }
    httpd_config_t conf = HTTPD_DEFAULT_CONFIG();
    conf.server_port = 4280;
    conf.ctrl_port = 34280;
    conf.max_uri_handlers = 1;
    // The owner, and others still proving themselves. Never purge the least
    // recently used: that let anyone on the network push the owner out.
    conf.max_open_sockets = SOCKETS;
    conf.open_fn = on_open;
    conf.close_fn = on_close;
    conf.stack_size = 6144;
    conf.recv_wait_timeout = 3;
    conf.send_wait_timeout = 3;
    // IDF 5.5.4 opens its sockets before allocating the HTTP task. If task
    // creation fails it frees the context but leaves the listener bound.
    // Do not compete with the two radios for a contiguous 6 KiB of SRAM.
#if CONFIG_FREERTOS_TASK_CREATE_ALLOW_EXT_MEM
    if (psramFound()) conf.task_caps = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
#endif
    const auto largest = heap_caps_get_largest_free_block(conf.task_caps);
    const auto result = largest >= conf.stack_size ? httpd_start(&server, &conf) : ESP_ERR_NO_MEM;
    if (result != ESP_OK) {
        Serial.printf("Wi-Fi server failed: %s (%d), stack block=%u\n", esp_err_to_name(result), int(result),
                      unsigned(largest));
        return false;
    }
    httpd_uri_t uri{};
    uri.uri = "/";
    uri.method = HTTP_GET;
    uri.handler = websocket;
    uri.is_websocket = true;
    if (httpd_register_uri_handler(server, &uri) != ESP_OK) {
        Serial.println("Wi-Fi server failed: WebSocket route");
        stop_server();
        return false;
    }
    return true;
}
bool serve() {
    if (!start_listener()) return false;
    listening = true;
    Serial.printf("[%lu ms] Wi-Fi server up: 4280, free internal=%u, largest=%u\n",millis(),
                  unsigned(heap_caps_get_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT)),
                  unsigned(heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT)));
    return true;
}
void advertise() {
    if (prepare_bonjour()) {
        MDNS.addService("minidisplay", "tcp", 4280);
        MDNS.addServiceTxt("minidisplay", "tcp", "id", ble_get_mac_address());
    }
    configTzTime(cfg.tz, "pool.ntp.org");
    clock_set = true;
}
void join() {
    failure = 0;
    began = millis();
    WiFi.persistent(false);
    WiFi.mode(WIFI_STA);
    sleep_request = -1;
    radio_sleep(false);
    WiFi.setAutoReconnect(!waiting);
    fast_join=!waiting && hint.channel>0 && !strncmp(hint.ssid,cfg.ssid,sizeof(hint.ssid));
    if (fast_join) {
        // Request the last lease from DHCP. Never assert a stale static IP
        // that the router could already have handed to another device.
        if (auto* net=esp_netif_get_handle_from_ifkey("WIFI_STA_DEF")) {
            esp_netif_dhcpc_option(net,ESP_NETIF_OP_SET,ESP_NETIF_REQUESTED_IP_ADDRESS,&hint.ip,sizeof(hint.ip));
        }
    }
    const auto rc = fast_join ? WiFi.begin(cfg.ssid,cfg.pass,hint.channel,hint.bssid) : WiFi.begin(cfg.ssid, cfg.pass);
    if (rc == WL_CONNECT_FAILED) failure = 2;
    else prepare_bonjour();
}
// Removing a key only marks it. Erase the old bytes, a Wi-Fi password too.
void purge_removed() {
    nvs_handle_t h;
    if (nvs_open("mini", NVS_READWRITE, &h) != ESP_OK) return;
    const esp_err_t err = nvs_purge_all(h);
    if (err != ESP_OK) Serial.printf("Wi-Fi: purge failed: %s\n", esp_err_to_name(err));
    nvs_close(h);
}
} // namespace
bool wifi_needs_tap() {
    Preferences p;
    if (!p.begin("mini", true)) return true;
    const bool on = p.getBool("tap", false);
    p.end();
    return on;
}
bool wifi_set_needs_tap(bool on) {
    Preferences p;
    if (!p.begin("mini", false)) return false;
    const bool ok = on ? p.putBool("tap", true) == 1 : !p.isKey("tap") || p.remove("tap");
    p.end();
    return ok;
}
void wifi_start() {
    if (!board_caps().has_wifi) return;
    WiFi.onEvent(
        [](WiFiEvent_t, WiFiEventInfo_t i) {
            int r = i.wifi_sta_disconnected.reason;
            lost_ip = true;
            if (r == WIFI_REASON_NO_AP_FOUND || r == WIFI_REASON_NO_AP_FOUND_W_COMPATIBLE_SECURITY ||
                r == WIFI_REASON_NO_AP_FOUND_IN_AUTHMODE_THRESHOLD || r == WIFI_REASON_NO_AP_FOUND_IN_RSSI_THRESHOLD)
                failure = 1;
            if (r == WIFI_REASON_AUTH_FAIL || r == WIFI_REASON_4WAY_HANDSHAKE_TIMEOUT ||
                r == WIFI_REASON_HANDSHAKE_TIMEOUT)
                failure = 2;
        },
        ARDUINO_EVENT_WIFI_STA_DISCONNECTED);
    WiFi.onEvent([](WiFiEvent_t, WiFiEventInfo_t) { lost_ip = true; }, ARDUINO_EVENT_WIFI_STA_LOST_IP);
    Preferences pref;
    if (pref.begin("mini", true)) {
        if (pref.getBytesLength("ap")==sizeof(hint)) pref.getBytes("ap",&hint,sizeof(hint));
        if (pref.getBytes("network", &cfg, sizeof(cfg)) != sizeof(cfg)) cfg = {};
        pref.end();
    }
    if (cfg.ssid[0]) join();
}
bool wifi_clock_valid() {
    return clock_set && time(nullptr) > 1700000000;
}
const char* wifi_network() { return cfg.ssid; }
bool wifi_online() {
    const uint32_t id=owner.load();
    return id != 0 && processed.load()==id && (uint32_t)(millis() - heard.load()) < 20000;
}
uint32_t wifi_owner() { return owner.load(); }
bool wifi_send(const char* json) { return wifi_send_to(owner.load(), json); }
bool wifi_send_to(uint32_t peer, const char* json) {
    if (!peer || peer != owner || !wifi_online() || !server || !json || strlen(json) > 500) return false;
    auto* m = static_cast<Message*>(malloc(sizeof(Message)));
    if (!m) return false;
    m->id = peer;
    strcpy(m->data, json);
    if (httpd_queue_work(server, transmit, m) == ESP_OK) return true;
    free(m);
    return false;
}
const char* wifi_take() {
    static Message m;
    if (inbox && xQueueReceive(inbox, &m, 0) == pdTRUE && owner == m.id) {
        if (processed.load() != m.id) Serial.println("Wi-Fi: main loop received owner payload");
        heard = millis();
        processed = m.id;
        return m.data;
    }
    return nullptr;
}
#include "wifi_setup.inc"
bool wifi_busy() { return waiting || scanning; }

// Exercise real HTTPD and its WebSocket route without joining, advertising,
// provisioning or disturbing a saved profile. Only available over USB.
void wifi_check() {
    if (server || cfg.ssid[0] || scanning || waiting || !board_caps().has_wifi) {
        Serial.println("Wi-Fi check skipped: configured or busy");
        return;
    }
    WiFi.persistent(false);
    const bool was_off = WiFi.getMode() == WIFI_OFF;
    WiFi.mode(WIFI_STA);
    Serial.printf("Wi-Fi check: largest internal=%u, PSRAM=%u\n",
                  unsigned(heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT)),
                  unsigned(heap_caps_get_largest_free_block(MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT)));
    unsigned passed = 0;
    for (int i = 0; i < 3 && start_listener(); ++i) {
        stop_server();
        if (server) break;
        ++passed;
    }
    if (was_off) WiFi.mode(WIFI_OFF);
    Serial.printf("Wi-Fi check: %u/3 listen and stop on TCP 4280\n", passed);
}
#endif
