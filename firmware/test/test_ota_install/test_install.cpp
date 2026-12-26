// Exercise the production OTA handlers and tick against two in-memory slots.
// Stub only the ESP, crypto and display boundary. SHA-256 on the sender is
// independently checked in the encrypted loopback test.
#include <unity.h>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include "ota_proto.h"
#include "ota_ui.h"

namespace {
constexpr auto CLAWD_ENV = "waveshare_amoled_216";
using portMUX_TYPE = int;
constexpr int portMUX_INITIALIZER_UNLOCKED = 0;
void portENTER_CRITICAL(int*) {}
void portEXIT_CRITICAL(int*) {}
struct { void printf(const char*, ...) {} void println(const char*) {} } Serial;
constexpr int MALLOC_CAP_INTERNAL=1, MALLOC_CAP_8BIT=2, MALLOC_CAP_SPIRAM=4;
unsigned allocated;
void* heap_caps_malloc(size_t n, int) { ++allocated; return malloc(n); }
void heap_caps_free(void* ptr) { if (ptr) --allocated; free(ptr); }
int heap_caps_get_free_size(int) { return 90000; }
int heap_caps_get_largest_free_block(int) { return 81000; }
uint32_t uptime, owner_id, saved_target;
int battery;
bool plugged, busy, fetching;
uint32_t millis() { return uptime; }
uint32_t wifi_owner() { return owner_id; }
bool wifi_busy() { return busy; }
bool weather_fetching() { return fetching; }
bool power_hal_is_vbus_in() { return plugged; }
int power_hal_battery_pct() { return battery; }
struct Caps { bool rgb_panel; };
Caps board_caps() { return {false}; }
void ble_hold_advertising() {}
void ble_disconnect_all() {}
void idle_note_activity() {}
void lv_refr_now(void*) {}
std::string receipt;
bool wifi_send_to(uint32_t peer, const char* data) {
    if (peer != owner_id) return false;
    receipt = data;
    return true;
}
void ble_ota_reply(const uint8_t*, size_t, uint16_t) {}
struct Preferences {
    bool begin(const char*, bool) { return true; }
    void end() {}
    bool isKey(const char*) { return saved_target != 0; }
    size_t putUInt(const char*, uint32_t value) { saved_target = value; return 4; }
    uint32_t getUInt(const char*, int) { return saved_target; }
    bool remove(const char*) { saved_target = 0; return true; }
};
struct esp_partition_t { uint32_t address, size; const char* label; };
const esp_partition_t old_slot{65536, 3342336, "original"}, next_slot{3407872, 3342336, "candidate"};
const esp_partition_t *running_slot, *boot_slot;
using esp_ota_handle_t = int;
using esp_err_t = int;
using esp_ota_img_states_t = int;
constexpr int ESP_OK=0, ESP_ERR_OTA_VALIDATE_FAILED=1, OTA_WITH_SEQUENTIAL_WRITES=2, ESP_OTA_IMG_PENDING_VERIFY=3;
bool trial_boot;
std::vector<uint8_t> staging;
const char* esp_err_to_name(int) { return "mock"; }
const esp_partition_t* esp_ota_get_running_partition() { return running_slot; }
const esp_partition_t* esp_ota_get_next_update_partition(void*) { return running_slot==&old_slot ? &next_slot : &old_slot; }
int esp_ota_get_state_partition(const esp_partition_t*,int* s) { *s=trial_boot ? 3 : 0; return 0; }
int esp_ota_begin(const esp_partition_t* p,int,int*) {
    if (p==running_slot) return -1;
    staging.clear(); return 0;
}
void esp_ota_abort(int) {}
int esp_ota_write(int, const uint8_t* bytes,size_t n) { staging.insert(staging.end(),bytes,bytes+n); return 0; }
int esp_ota_end(int) { return 0; }
int esp_ota_set_boot_partition(const esp_partition_t* p) { boot_slot=p; return 0; }
int confirm_calls;
bool fail_confirm;
int esp_ota_mark_app_valid_cancel_rollback() {
    ++confirm_calls;
    if (fail_confirm) return -1;
    trial_boot=false;
    return 0;
}
void esp_restart() {
    if (trial_boot) boot_slot=&old_slot;
    trial_boot=running_slot!=boot_slot && boot_slot==&next_slot;
    running_slot=boot_slot;
}
void esp_ota_mark_app_invalid_rollback_and_reboot() { esp_restart(); }
bool fail_hash;
struct Sha256 {
    bool start() { return true; }
    bool add(const uint8_t*,size_t) { return true; }
    bool finish(uint8_t* digest) { memset(digest,0x55,32); return !fail_hash; }
    void stop() {}
};
}
void ota_ui_show(OtaUiPhase, int) {}
bool ui_tap, needs_tap;
bool ota_ui_take_tap() { const bool t = ui_tap; ui_tap = false; return t; }
bool wifi_needs_tap() { return needs_tap; }
bool wifi_set_needs_tap(bool on) { needs_tap = on; return true; }
void ota_ui_hide() {}

#define MINI_OTA_HOST_TEST
#include "../../src/ota.cpp"

static void boot() {
    // Only volatile receiver state disappears on power loss.
    if (ring_buf) heap_caps_free(ring_buf);
    ring_buf=nullptr;
    req_begin=req_end=req_drop=req_abort=handle_open=payload_ok=pending_verify=verify_wifi=false;
    ota_conn=NO_CONN;
    wifi_peer=0;
    state=IDLE;
    uptime=0;
    ota_init();
}
void setUp() {
    fail_confirm=false;
    confirm_calls=0;
    saved_target=0;
    owner_id=17;
    plugged=busy=fetching=trial_boot=ui_tap=needs_tap=false;
    ota_gate_reset(&gate);
    battery=30;
    running_slot=boot_slot=&old_slot;
    boot();
}
void tearDown() {
    boot();
    TEST_ASSERT_EQUAL(0,allocated);
}
static void transfer(const std::vector<uint8_t>& packet, uint32_t peer=17) {
    receipt.clear();
    ota_on_frame(packet.data(),packet.size(),OTA_WIFI_CONN,OTA_WIFI_CHUNK,peer);
    ota_tick();
}
static std::vector<uint8_t> begin_image() {
    std::vector<uint8_t> v={OTA_OP_BEGIN,0,32,0,0}; // 8192
    v.resize(37,0x55);
    v.insert(v.end(),CLAWD_ENV,CLAWD_ENV+strlen(CLAWD_ENV));
    return v;
}
static void half(bool second=false) {
    std::vector<uint8_t> v={OTA_OP_DATA,0,uint8_t(second?16:0),0,0};
    v.resize(OTA_WIFI_CHUNK+5,second?2:1);
    transfer(v,owner_id);
}
static void test_begin_checks_owner_board_power_and_busy() {
    auto image=begin_image();
    transfer(image,12);
    TEST_ASSERT_FALSE(ota_active());
    image.back()='X';
    transfer(image);
    TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[133,3]"));
    for (int pct : {-1,0,29}) {
        battery=pct;
        transfer(begin_image());
        TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[133,14]"));
    }
    plugged=true;
    fetching=true; transfer(begin_image()); TEST_ASSERT_FALSE(ota_active());
    fetching=false; busy=true; transfer(begin_image()); TEST_ASSERT_FALSE(ota_active());
    busy=false; transfer(begin_image()); TEST_ASSERT_TRUE(ota_wifi_receiving(17));
    TEST_ASSERT_EQUAL(1,allocated);
    const uint8_t abort=OTA_OP_ABORT;
    ota_on_frame(&abort,1,12,247); ota_tick();
    TEST_ASSERT_TRUE(ota_active());
    transfer({OTA_OP_ABORT});
    TEST_ASSERT_FALSE(ota_active());
    TEST_ASSERT_EQUAL(0,allocated);
}
static void test_a_network_from_bluetooth_waits_for_a_tap() {
    needs_tap=true;
    transfer(begin_image());
    TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[134,30]"));
    half();
    TEST_ASSERT_FALSE(ota_wifi_receiving(17));
    TEST_ASSERT_EQUAL(0,allocated);
    uptime=1500; ui_tap=true; ota_tick();
    TEST_ASSERT_TRUE(ota_wifi_receiving(17));
    TEST_ASSERT_FALSE(needs_tap);
    transfer({OTA_OP_ABORT});
    // Nobody taps: refused, and the next one still asks.
    needs_tap=true;
    transfer(begin_image());
    uptime+=30001; ota_tick();
    TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[133,12]"));
    TEST_ASSERT_FALSE(ota_active());
    TEST_ASSERT_TRUE(needs_tap);
    // The peer that asked is gone: the question goes with it.
    uptime+=31000;
    transfer(begin_image());
    TEST_ASSERT_TRUE(ota_active());
    owner_id=18; ota_tick();
    TEST_ASSERT_FALSE(ota_active());
}
static void test_lost_at_half_and_clean_retry() {
    transfer(begin_image()); half();
    TEST_ASSERT_EQUAL(4096,staging.size());
    owner_id=0; ota_tick();
    TEST_ASSERT_FALSE(ota_active());
    TEST_ASSERT_EQUAL(0,allocated);
    TEST_ASSERT_TRUE(boot_slot==&old_slot);
    owner_id=23; transfer(begin_image(),23);
    TEST_ASSERT_EQUAL(0,staging.size());
    half(); half(true); transfer({OTA_OP_END},23);
    TEST_ASSERT_TRUE(boot_slot==&next_slot);
    TEST_ASSERT_EQUAL(8192,staging.size());
}
static void test_power_loss_and_bad_hash_leave_slot_unchanged() {
    transfer(begin_image()); half();
    esp_restart(); boot();
    TEST_ASSERT_TRUE(running_slot==&old_slot);
    auto packet=begin_image(); packet[12]^=1;
    transfer(packet); half(); half(true); transfer({OTA_OP_END});
    TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[133,6]"));
    TEST_ASSERT_TRUE(boot_slot==&old_slot);
    TEST_ASSERT_EQUAL(0,allocated);
    // A checksum that can't be worked out is a wrong one.
    receipt.clear();
    fail_hash=true;
    transfer(begin_image()); half(); half(true); transfer({OTA_OP_END});
    fail_hash=false;
    TEST_ASSERT_NOT_NULL(strstr(receipt.c_str(),"[133,6]"));
    TEST_ASSERT_TRUE(boot_slot==&old_slot);
    TEST_ASSERT_EQUAL(0,allocated);
}
static void start_trial() {
    transfer(begin_image()); half(); half(true); transfer({OTA_OP_END});
    TEST_ASSERT_TRUE(boot_slot==&next_slot);
    esp_restart(); boot();
    TEST_ASSERT_TRUE(ota_pending());
}
static void test_boot_needs_owner_usage_on_original_transport() {
    start_trial();
    ota_on_owner_link(); ota_on_payload(1); ota_on_payload(3);
    uptime=65000; ota_tick();
    TEST_ASSERT_TRUE(ota_pending());
    ota_on_payload(2); ota_tick();
    TEST_ASSERT_FALSE(ota_pending());
    TEST_ASSERT_EQUAL(0,saved_target);
    esp_restart(); boot(); TEST_ASSERT_TRUE(running_slot==&next_slot);
}
static void test_unconfirmed_reset_and_timeout_roll_back() {
    start_trial();
    esp_restart(); boot();
    TEST_ASSERT_TRUE(running_slot==&old_slot);
    start_trial();
    uptime=90000; ota_tick();
    TEST_ASSERT_TRUE(running_slot==&old_slot);
}
static void test_confirmation_failure_is_rate_limited_and_still_rolls_back() {
    start_trial();
    fail_confirm=true;
    ota_on_payload(2);
    for (uptime=0; uptime<90000; uptime+=10) ota_tick();
    TEST_ASSERT_EQUAL(18,confirm_calls);
    TEST_ASSERT_TRUE(ota_pending());
    ota_tick();
    TEST_ASSERT_TRUE(running_slot==&old_slot);
}
static void test_confirmation_retry_recovers() {
    start_trial();
    fail_confirm=true;
    ota_on_payload(2); ota_tick();
    fail_confirm=false;
    uptime=5000; ota_tick();
    TEST_ASSERT_FALSE(ota_pending());
    TEST_ASSERT_EQUAL(2,confirm_calls);
}
static void test_bluetooth_still_needs_tap() {
    auto b=begin_image();
    ota_on_frame(b.data(),b.size(),1,247);
    ota_tick();
    TEST_ASSERT_EQUAL(CONFIRMING,state);
    TEST_ASSERT_EQUAL(0,allocated);
}
int main(int,char**) {
    UNITY_BEGIN();
    RUN_TEST(test_begin_checks_owner_board_power_and_busy);
    RUN_TEST(test_a_network_from_bluetooth_waits_for_a_tap);
    RUN_TEST(test_lost_at_half_and_clean_retry);
    RUN_TEST(test_power_loss_and_bad_hash_leave_slot_unchanged);
    RUN_TEST(test_boot_needs_owner_usage_on_original_transport);
    RUN_TEST(test_unconfirmed_reset_and_timeout_roll_back);
    RUN_TEST(test_confirmation_failure_is_rate_limited_and_still_rolls_back);
    RUN_TEST(test_confirmation_retry_recovers);
    RUN_TEST(test_bluetooth_still_needs_tap);
    return UNITY_END();
}
