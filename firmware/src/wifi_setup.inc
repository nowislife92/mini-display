// Setup state machine shared with the native fake radio and preferences test.
// Keep the previous profile in NVS until the candidate can actually serve.
static uint32_t served_ip = 0, last_attempt = 0, retry_delay = 0;
static unsigned failures = 0;
static uint32_t scanning = 0, scan_started = 0, last_sent = 0;
static uint16_t scan_index = 0;
static bool scan_powered_up = false;
// Keep the request transport independent of the active usage link.
static bool setup_usb = false;
static bool setup_reply(const char* msg) {
    return setup_usb ? cable_event(msg) : ble_send_json(msg);
}
static void stop_scan() {
    if (scanning) {
        WiFi.scanDelete();
        if (scan_powered_up && !cfg.ssid[0]) WiFi.mode(WIFI_OFF);
    }
    scan_powered_up = false;
    scanning = 0;
}
static void scan_done(bool ok) {
    char out[96];
    snprintf(out, sizeof(out), "{\"wifi\":{\"scan\":%lu,\"done\":true,\"ok\":%s}}",
             (unsigned long)scanning, ok ? "true" : "false");
    setup_reply(out);
    stop_scan();
}
// USB is polled. Walk the radio's results only when the host is ready
// for a page, instead of pushing up to 128 events into six queue slots.
bool wifi_scan_page(char* out, size_t capacity) {
    if (!scanning || !setup_usb || capacity < 256) return false;
    const int n = WiFi.scanComplete();
    if (n == WIFI_SCAN_RUNNING && uint32_t(millis() - scan_started) < 12000) return false;
    JsonDocument page;
    auto w = page["wifi"].to<JsonObject>();
    w["scan"] = scanning;
    w["ok"] = n >= 0;
    w["done"] = false;
    auto aps = w["aps"].to<JsonArray>();
    while (scan_index < n && scan_index < 128) {
        const int i = scan_index++;
        auto name = WiFi.SSID(i);
        if (!name.length() || name.length() > 32 || strpbrk(name.c_str(), "\r\n\t")) continue;
        auto ap = aps.add<JsonArray>();
        ap.add(name);
        ap.add(WiFi.RSSI(i));
        ap.add(WiFi.encryptionType(i) != WIFI_AUTH_OPEN);
        if (measureJson(page) >= capacity) {
            aps.remove(aps.size()-1);
            --scan_index;
            break;
        }
    }
    if (n < 0 || scan_index >= n || scan_index >= 128) {
        w["done"] = true;
        stop_scan();
    }
    if (page.overflowed()) { scan_done(false); return false; }
    serializeJson(page, out, capacity);
    return true;
}
static void scan_tick() {
    if (!scanning || uint32_t(millis() - last_sent) < 65) return;
    if (setup_usb) {
        if (!cable_online() || uint32_t(millis()-scan_started) >= 28000) stop_scan();
        return;
    }
    if (!ble_provision_allowed()) {
        stop_scan();
        return;
    }
    const int n = WiFi.scanComplete();
    if (n == WIFI_SCAN_RUNNING && uint32_t(millis() - scan_started) < 12000) return;
    if (n < 0) return scan_done(false);
    // One network per notification. The Mac merges repeated names and
    // ranks by signal (the same name can be broadcast by several radios).
    while (scan_index < n && scan_index < 128) {
        const int i = scan_index++;
        auto name = WiFi.SSID(i);
        if (!name.length() || name.length() > 32 || strpbrk(name.c_str(), "\r\n\t")) continue;
        JsonDocument d;
        auto w = d["wifi"].to<JsonObject>();
        w["scan"] = scanning;
        auto a = w["ap"].to<JsonArray>();
        a.add(name.c_str());
        a.add(WiFi.RSSI(i));
        a.add(WiFi.encryptionType(i) != WIFI_AUTH_OPEN);
        char out[150];
        if (measureJson(d) >= sizeof(out)) continue;
        serializeJson(d, out, sizeof(out));
        last_sent = millis();
        if (!setup_reply(out)) scan_done(false);
        return;
    }
    scan_done(true);
}
static void reset_attempts() {
    served_ip = 0;
    retry_delay = failures = 0;
}
static Setup previous{};
static void rollback_setup(const char* error) {
    reset_attempts();
    stop_server();
    stop_bonjour();
    WiFi.disconnect(true, true);
    clock_set = false;
    waiting = false;
    cfg = previous;
    previous = {};
    ui_v2_join_failed();
    if (cfg.ssid[0]) join();
    char msg[72];
    snprintf(msg, sizeof(msg), "{\"wifi\":{\"ok\":false,\"err\":\"%s\"}}", error);
    setup_reply(msg);
}

// False while the saved network is still there: the next start would join it.
static bool erase_network() {
    Preferences pref;
    if (!pref.begin("mini", false)) return false;
    if (pref.isKey("network")) pref.remove("network");
    const bool gone = !pref.isKey("network");
    if (gone) {
        if (pref.isKey("ap")) pref.remove("ap");
        hint={};
    }
    pref.end();
    return gone;
}
void wifi_forget() {
    stop_scan();
    reset_attempts();
    stop_server();
    stop_bonjour();
    if (cfg.ssid[0]) WiFi.disconnect(true, true);
    cfg = {};
    previous = {};
    waiting = false;
    clock_set = false;
    erase_network();
    purge_removed();
    ui_v2_joining(nullptr);
}
bool wifi_provision(const char* json, bool usb) {
    if (!board_caps().has_wifi) return false;
    JsonDocument parsed;
    if (deserializeJson(parsed, json)) return false;
    auto w = parsed["wifi"].as<JsonObjectConst>();
    if (!w || (usb && !FactoryGate::matches(ble_get_mac_address(), w["id"].as<const char*>()))) return false;
    if (waiting || scanning) return false;
    setup_usb = usb;
    if (w["forget"] | false) {
        // Both sides keep the network if it can't be erased.
        if (!erase_network()) return setup_reply("{\"wifi\":{\"ok\":false,\"err\":\"storage\"}}");
        wifi_forget();
        return setup_reply("{\"wifi\":{\"ok\":true,\"forgotten\":true}}");
    }
    if (w["scan"].is<uint32_t>() && (scanning = w["scan"].as<uint32_t>())) {
        WiFi.persistent(false);
        scan_powered_up = WiFi.getMode() == WIFI_OFF;
        scan_started = last_sent = millis();
        scan_index = 0;
        // Arduino's default minimum is 100 ms. A lower maximum by itself
        // leaves an invalid range and a scan can outlast a usage receipt.
        const bool joined = WiFi.isConnected();
        WiFi.setScanActiveMinTime(joined ? 18 : 70);
        if (WiFi.scanNetworks(true, false, false, joined ? 45 : 180) == WIFI_SCAN_FAILED)
            scan_done(false);
        return true;
    }
    const char* name = w["ssid"] | "";
    const char* pass = w["pass"] | "";
    const char* tz = w["tz"] | "";
    const char* key = w["key"] | "";
    if (!*name || strlen(name) > 32 || strlen(pass) > 64 || !*tz || strlen(tz) > 80 || strlen(key) != 64)
        return false;
    Setup next{};
    strcpy(next.ssid, name);
    strcpy(next.pass, pass);
    strcpy(next.tz, tz);
    for (int i = 0; i < 32; ++i) {
        char pair[] = {key[2 * i], key[2 * i + 1], 0};
        if (!isxdigit(pair[0]) || !isxdigit(pair[1])) return false;
        next.key[i] = strtoul(pair, nullptr, 16);
    }
    if (!stop_server()) {
        setup_reply("{\"wifi\":{\"ok\":false,\"err\":\"server\"}}");
        return true;
    }
    previous = cfg;
    reset_attempts();
    stop_bonjour();
    if (cfg.ssid[0]) WiFi.disconnect(true, true);
    cfg = next;
    waiting = true;
    clock_set = false;
    ui_v2_joining(cfg.ssid);
    join();
    return true;
}
void wifi_tick() {
    scan_tick();
    drop_strangers(5000);
    if (!cfg.ssid[0]) return;
    const bool disconnected = lost_ip.exchange(false);
    const uint32_t ip = WiFi.isConnected() ? current_ip() : 0;
    radio_sleep(ip && uint32_t(millis() - joined_ms) >= 30000 && !wifi_online());
    if (waiting && uint32_t(millis() - began) >= 24000) {
        rollback_setup(ip ? "server" : "timeout");
        return;
    }
    // An active scan hops off the home channel. A transient STA status
    // during a scan is not a loss of the assigned IP.
    if (scanning && served_ip && !disconnected && !ip) return;
    if (disconnected || served_ip != ip) {
        if (listening && !stop_server()) {
            // Do not publish the new IP until the old listener is gone.
            lost_ip = true;
            return;
        }
        reset_attempts();
        served_ip = ip;
        if (ip) {fast_join=false;log_join(); if (!waiting) remember_ap();}
    }
    if (!ip) {
        if (fast_join && (failure || uint32_t(millis()-began)>2400)) {
            fast_join=false;
            WiFi.disconnect();
            WiFi.begin(cfg.ssid,cfg.pass);
            began=millis();
            return;
        }
        const int reason = failure;
        if (waiting && reason) {
            rollback_setup(reason == 1 ? "notfound" : "auth");
            return;
        }
        if (!scanning && uint32_t(millis() - began) > 30000) {
            began = millis();
            WiFi.reconnect();
        }
        return;
    }
    if (listening || uint32_t(millis() - last_attempt) < retry_delay) return;
    last_attempt = millis();
    if (!serve()) {
        if (waiting) {
            rollback_setup("server");
            return;
        }
        static const uint32_t backoff[] = {1000, 2000, 5000, 10000, 30000};
        retry_delay = backoff[failures];
        if (failures < 4) ++failures;
        return;
    }
    if (waiting) {
        Preferences pref;
        const bool changed = memcmp(&previous, &cfg, sizeof(cfg)) != 0;
        if (changed && !setup_usb && !wifi_set_needs_tap(true)) {
            rollback_setup("storage");
            return;
        }
        const bool opened = pref.begin("mini", false);
        const bool saved = !changed || (opened && pref.putBytes("network", &cfg, sizeof(cfg)) == sizeof(cfg));
        if (opened) pref.end();
        if (!saved) {
            rollback_setup("storage");
            return;
        }
        char msg[128];
        snprintf(msg, sizeof(msg), "{\"wifi\":{\"ok\":true,\"ip\":\"%s\",\"id\":\"%s\"}}",
                 WiFi.localIP().toString().c_str(), ble_get_mac_address());
        // Without a setup reply the Mac retains the old key. Restore that
        // profile both in memory and across the next boot.
        if (!setup_reply(msg)) {
            if (changed && pref.begin("mini", false)) {
                if (previous.ssid[0]) pref.putBytes("network", &previous, sizeof(previous));
                else pref.remove("network");
                pref.end();
            }
            rollback_setup("link");
            return;
        }
        if (changed && setup_usb) wifi_set_needs_tap(false);
        previous = {};
        remember_ap();
        waiting = false;
        WiFi.setAutoReconnect(true);
        ui_v2_joining(nullptr);
    }
    advertise();
}
