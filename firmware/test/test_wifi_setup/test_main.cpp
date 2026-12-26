// Drive production setup with an in-memory radio and NVS, never a real network.
#include <atomic>
#include <unity.h>
#include <ArduinoJson.h>
#include <string>
#include <cstring>

struct Setup {
    char ssid[33], pass[65], tz[81];
    uint8_t key[32];
};
static Setup cfg, saved;
static int writes;
static bool waiting, listening, clock_set, writable, connected, can_serve;
static uint32_t now_ms, began;
static int failure;
static std::string answer, joined;
struct Preferences {
    bool begin(const char*, bool) { return true; }
    size_t putBytes(const char*, const void* data, size_t size) {
        if (!writable) return 0;
        ++writes;
        memcpy(&saved, data, size);
        return size;
    }
    void remove(const char*) { if (writable) saved = {}; }
    bool isKey(const char* key) { return !strcmp(key, "network") && saved.ssid[0]; }
    void end() {}
};
static bool stop_ok;
static int radio_mode;
static const int WIFI_OFF = 0;
static int attempts, stops, scan_result;
static uint32_t ip;
static std::atomic<bool> lost_ip;
static const int WIFI_SCAN_RUNNING = -1, WIFI_SCAN_FAILED = -2, WIFI_AUTH_OPEN = 0;
static uint32_t current_ip() { return ip; }
static bool ble_provision_allowed() { return true; }
static bool needs_tap;
static bool wifi_set_needs_tap(bool on) { if (!writable) return false; needs_tap = on; return true; }
static void purge_removed() {}
static void drop_strangers(uint32_t) {}
static bool saving, owner_live, bonjour_running;
static uint32_t joined_ms;
static bool wifi_online() { return owner_live; }
static void stop_bonjour() { bonjour_running = false; }
static void radio_sleep(bool save) { saving = save; }
static void log_join() { joined_ms=now_ms; saving=false; }
static void advertise() {}
static bool fast_join=false;
static int hint=0;
static void remember_ap(){hint=1;}
struct Radio {
    int getMode() { return radio_mode; }
    void mode(int m) { radio_mode = m; }
    void scanDelete() {}
    void persistent(bool) {}
    void setAutoReconnect(bool) {}
    int scanComplete() { return scan_result; }
    void setScanActiveMinTime(int) {}
    int scanNetworks(bool, bool, bool, int) { radio_mode = 1; return WIFI_SCAN_RUNNING; }
    std::string SSID(int) { return "Demo"; }
    int RSSI(int) { return -55; }
    int encryptionType(int) { return 1; }
    void begin(const char* ssid,const char*){joined=ssid;}
    void disconnect(bool=false, bool=false) { connected = false; }
    bool isConnected() { return connected; }
    void reconnect() {}
    Radio localIP() { return *this; }
    std::string toString() { return "192.0.2.1"; }
} WiFi;
static bool stop_server() { ++stops; if (!stop_ok) return false; listening = false; return true; }
static void join() { began = now_ms; joined = cfg.ssid; }
static bool serve() { ++attempts; return listening = can_serve; }
static uint32_t millis() { return now_ms; }
static bool notify_ok = true;
static bool ble_send_json(const char* json) { answer = json; return notify_ok; }
static const char* ble_get_mac_address() { return "aa:bb:cc:dd:ee:ff"; }
static bool usb_connected;
static std::string usb_answer;
static bool cable_online() { return usb_connected; }
static bool cable_event(const char* data) {
    if (!usb_connected) return false;
    usb_answer = data;
    return true;
}
#include "factory_gate.h"
bool wifi_provision(const char*, bool usb=false);
static bool failed_view;
static void ui_v2_join_failed() { failed_view=true; }
static void ui_v2_joining(const char*) {}
struct Caps { bool has_wifi; };
static Caps board_caps() { return {true}; }

#include "wifi_setup.inc"

static const char* request = R"({"wifi":{"ssid":"new","tz":"UTC0","key":"0000000000000000000000000000000000000000000000000000000000000000"}})";
void setUp() {
    usb_connected=true;
    usb_answer.clear();
    needs_tap=false;
    saving=owner_live=false;
    bonjour_running=true;
    joined_ms=0;
    cfg = {};
    strcpy(cfg.ssid, "old");
    cfg.key[0] = 42;
    saved = cfg;
    writes = 0;
    stop_ok = true;
    radio_mode = WIFI_OFF;
    ip = 1;
    reset_attempts();
    attempts = stops = failure = scan_result = scanning = 0;
    lost_ip = false;
    notify_ok = true;
    failed_view = false;
    now_ms = 0;
    answer.clear();
    waiting = listening = connected = false;
    can_serve = writable = true;
}
void tearDown() {}
static void restarts_and_lost_bonds_do_not_replace_the_network() {
    const auto original = saved;
    for (int boot=0; boot<10; ++boot) {
        cfg = saved;
        owner_live = false;
        connected = false;
        reset_attempts();
        join();
        TEST_ASSERT_EQUAL_STRING("old", joined.c_str());
        connected = true;
        wifi_tick();
        owner_live = true;
        wifi_tick();
        TEST_ASSERT_EQUAL_MEMORY(&original,&saved,sizeof(saved));
    }
    TEST_ASSERT_EQUAL(0,writes);
    TEST_ASSERT_TRUE(wifi_provision(request));
    connected = false;
    failure = 2;
    wifi_tick();
    TEST_ASSERT_EQUAL_MEMORY(&original,&saved,sizeof(saved));
    TEST_ASSERT_EQUAL_MEMORY(&original,&cfg,sizeof(cfg));
    TEST_ASSERT_EQUAL(0,writes);
}
static void completed_change_writes_once() {
    for (int i=0;i<2;++i) {
        TEST_ASSERT_TRUE(wifi_provision(request));
        connected=true;
        wifi_tick();
        TEST_ASSERT_EQUAL_STRING("new",saved.ssid);
        TEST_ASSERT_EQUAL(0,saved.key[0]);
    }
    TEST_ASSERT_EQUAL(1,writes);
}
static void timeout_restores_profile() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    TEST_ASSERT_EQUAL_STRING("old", saved.ssid);
    now_ms = 24001;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("old", joined.c_str());
    TEST_ASSERT_TRUE(failed_view);
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "timeout"));
}
static void commit_after_service_ready() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    connected = true;
    can_serve = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("new", saved.ssid);
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "\"ok\":true"));
}
static void failed_save_rolls_back() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    writable = false;
    connected = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("old", joined.c_str());
    TEST_ASSERT_EQUAL_STRING("old", saved.ssid);
    TEST_ASSERT_FALSE(listening);
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "\"ok\":false"));
}
static void lost_notification_restores_previous_key() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    connected = true;
    notify_ok = false;
    wifi_tick();
    notify_ok = true;
    TEST_ASSERT_EQUAL_STRING("old", saved.ssid);
    TEST_ASSERT_EQUAL_STRING("old", joined.c_str());
    TEST_ASSERT_FALSE(waiting);
}
static void server_failure_is_immediate_and_rolls_back() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    connected = true;
    can_serve = false;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("old", saved.ssid);
    TEST_ASSERT_EQUAL_STRING("old", joined.c_str());
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "server"));
    TEST_ASSERT_FALSE(waiting);
}
static void retry_and_reacquire() {
    connected = true;
    can_serve = false;
    now_ms = UINT32_MAX - 300;
    wifi_tick();
    for (unsigned dt : {1000, 2000, 5000, 10000, 30000, 30000}) {
        const int n = attempts;
        for (unsigned i = 1; i < dt; ++i) {
            ++now_ms;
            wifi_tick();
        }
        TEST_ASSERT_EQUAL_INT(n, attempts);
        ++now_ms;
        wifi_tick();
        TEST_ASSERT_EQUAL_INT(n+1, attempts);
    }
    can_serve = true;
    connected = false;
    wifi_tick();
    connected = true;
    for (int i = 0; i < 50; ++i) wifi_tick();
    TEST_ASSERT_EQUAL_INT(8, attempts);
    lost_ip = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_INT(9, attempts);
    ++ip;
    wifi_tick();
    TEST_ASSERT_EQUAL_INT(10, attempts);
    TEST_ASSERT_EQUAL_INT(2, stops);
    connected = false;
    wifi_tick();
    TEST_ASSERT_FALSE(listening);
}
static void early_radio_errors() {
    for (int r : {1,2}) {
        TEST_ASSERT_TRUE(wifi_provision(request));
        failure = r;
        wifi_tick();
        TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), r == 1 ? "notfound" : "auth"));
        TEST_ASSERT_FALSE(waiting);
    }
}
static void scan_while_unconfigured() {
    cfg = {};
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"scan":57}})"));
    scan_result = WIFI_SCAN_RUNNING;
    now_ms = 100;
    wifi_tick();
    TEST_ASSERT_TRUE(answer.empty());
    scan_result = 1;
    wifi_tick();
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "\"ap\":[\"Demo\",-55,true]"));
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "\"scan\":57"));
    wifi_tick();
    TEST_ASSERT_NULL(strstr(answer.c_str(), "done"));
    now_ms += 70;
    wifi_tick();
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "\"done\":true"));
    TEST_ASSERT_FALSE(scanning);
    TEST_ASSERT_EQUAL_INT(WIFI_OFF, radio_mode);
    TEST_ASSERT_EQUAL_INT(0, attempts);
}
static void failed_stop_preserves_the_serving_profile() {
    connected = true;
    wifi_tick();
    TEST_ASSERT_TRUE(listening);
    stop_ok = false;
    TEST_ASSERT_TRUE(wifi_provision(request));
    TEST_ASSERT_FALSE(waiting);
    TEST_ASSERT_NOT_NULL(strstr(answer.c_str(), "server"));
    TEST_ASSERT_EQUAL_STRING("old", cfg.ssid);
    ++ip;
    wifi_tick();
    TEST_ASSERT_EQUAL_INT(1,attempts);
    stop_ok = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_INT(2,attempts);
}
static void lost_access_point_retries_without_pin(){
    fast_join=true;
    began=0;now_ms=2500;connected=false;waiting=false;
    joined.clear();
    wifi_tick();
    TEST_ASSERT_FALSE(fast_join);
    TEST_ASSERT_EQUAL_STRING("old",joined.c_str());
}
static void radio_awake_while_joining_and_serving() {
    connected = true;
    now_ms = 0xfffffff0U;
    wifi_tick();
    TEST_ASSERT_FALSE(saving);
    now_ms += 29999;
    wifi_tick();
    TEST_ASSERT_FALSE(saving);
    now_ms++;
    wifi_tick();
    TEST_ASSERT_TRUE(saving);
    owner_live = true;
    wifi_tick();
    TEST_ASSERT_FALSE(saving);
    owner_live = false;
    ++ip;
    wifi_tick();
    TEST_ASSERT_FALSE(saving);
    wifi_forget();
    TEST_ASSERT_FALSE(bonjour_running);
}
static void a_network_set_over_bluetooth_needs_a_tap_to_update() {
    TEST_ASSERT_TRUE(wifi_provision(request));
    TEST_ASSERT_FALSE(needs_tap);
    connected = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("new", saved.ssid);
    TEST_ASSERT_TRUE(needs_tap);
    // The same network and key again changes nothing.
    needs_tap = false;
    TEST_ASSERT_TRUE(wifi_provision(request));
    connected = true;
    wifi_tick();
    TEST_ASSERT_FALSE(needs_tap);
    // Over USB, which can flash the board anyway, it is trusted.
    needs_tap = true;
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"id":"aa:bb:cc:dd:ee:ff","ssid":"other","tz":"UTC0","key":"0000000000000000000000000000000000000000000000000000000000000000"}})",true));
    connected = true;
    wifi_tick();
    TEST_ASSERT_EQUAL_STRING("other", saved.ssid);
    TEST_ASSERT_FALSE(needs_tap);
}
static void usb_requires_this_board_and_returns_to_sender() {
    TEST_ASSERT_FALSE(wifi_provision(request, true));
    TEST_ASSERT_FALSE(wifi_provision(R"({"wifi":{"scan":42,"id":"11:22:33:44:55:66"}})", true));
    TEST_ASSERT_FALSE(wifi_provision(R"({"wifi":{"forget":true}})", true));
    TEST_ASSERT_EQUAL_STRING("old", saved.ssid);
    TEST_ASSERT_FALSE(scanning);
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"id":"aa:bb:cc:dd:ee:ff","ssid":"new","tz":"UTC0","key":"0000000000000000000000000000000000000000000000000000000000000000"}})",true));
    connected = true;
    wifi_tick();
    TEST_ASSERT_TRUE(answer.empty());
    TEST_ASSERT_NOT_NULL(strstr(usb_answer.c_str(),"\"ok\":true"));
    TEST_ASSERT_EQUAL_STRING("new", saved.ssid);
    TEST_ASSERT_FALSE(needs_tap);
    // Not forgotten while it is still saved.
    writable = false;
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"forget":true,"id":"aa:bb:cc:dd:ee:ff"}})", true));
    TEST_ASSERT_NULL(strstr(usb_answer.c_str(),"forgotten"));
    TEST_ASSERT_NOT_NULL(strstr(usb_answer.c_str(),"storage"));
    TEST_ASSERT_EQUAL_STRING("new", cfg.ssid);
    writable = true;
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"forget":true,"id":"aa:bb:cc:dd:ee:ff"}})", true));
    TEST_ASSERT_NOT_NULL(strstr(usb_answer.c_str(),"forgotten"));
    TEST_ASSERT_TRUE(answer.empty());
    TEST_ASSERT_FALSE(saved.ssid[0]);
}
static void cable_scan_is_paged_and_does_not_fill_event_queue() {
    TEST_ASSERT_TRUE(wifi_provision(R"({"wifi":{"scan":42,"id":"aa:bb:cc:dd:ee:ff"}})", true));
    scan_result = WIFI_SCAN_RUNNING;
    char out[430];
    TEST_ASSERT_FALSE(wifi_scan_page(out, sizeof(out)));
    scan_result = 128;
    now_ms = 3000;
    wifi_tick();
    int count=0, pages=0;
    while (scanning && pages < 128) {
        TEST_ASSERT_TRUE(wifi_scan_page(out, sizeof(out)));
        TEST_ASSERT_TRUE(strlen(out)<sizeof(out));
        JsonDocument reply;
        TEST_ASSERT_FALSE(deserializeJson(reply,out));
        TEST_ASSERT_EQUAL(42,reply["wifi"]["scan"].as<int>());
        TEST_ASSERT_EQUAL(!scanning,reply["wifi"]["done"].as<bool>());
        count+=reply["wifi"]["aps"].size();
        ++pages;
    }
    TEST_ASSERT_EQUAL(128,count);
    TEST_ASSERT_TRUE(pages>1 && pages<20);
    TEST_ASSERT_TRUE(answer.empty() && usb_answer.empty());
    TEST_ASSERT_FALSE(wifi_scan_page(out,sizeof(out)));
}
int main(int, char**) {
    UNITY_BEGIN();
    RUN_TEST(restarts_and_lost_bonds_do_not_replace_the_network);
    RUN_TEST(completed_change_writes_once);
    RUN_TEST(a_network_set_over_bluetooth_needs_a_tap_to_update);
    RUN_TEST(usb_requires_this_board_and_returns_to_sender);
    RUN_TEST(cable_scan_is_paged_and_does_not_fill_event_queue);
    RUN_TEST(radio_awake_while_joining_and_serving);
    RUN_TEST(lost_access_point_retries_without_pin);
    RUN_TEST(failed_stop_preserves_the_serving_profile);
    RUN_TEST(server_failure_is_immediate_and_rolls_back);
    RUN_TEST(retry_and_reacquire);
    RUN_TEST(early_radio_errors);
    RUN_TEST(scan_while_unconfigured);
    RUN_TEST(timeout_restores_profile);
    RUN_TEST(commit_after_service_ready);
    RUN_TEST(lost_notification_restores_previous_key);
    RUN_TEST(failed_save_rolls_back);
    return UNITY_END();
}
