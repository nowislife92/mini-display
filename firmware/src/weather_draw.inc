// Weather is one draw layer over the existing screen. The clock and the
// header draw directly into their own layers, including the degree rings.
static lv_obj_t* forecast_layer;
static lv_obj_t* night_weather;
static char weather_headline[48];
static uint32_t weather_opened;
static bool weather_open;
static int weather_age_now() { return weather_age(weather_reading(), weather_now()); }
static int wx_degrees(int16_t c) {
    return int(lroundf(weather_settings().celsius ? c / 10.f : c * 0.18f + 32.f));
}
static const char* condition(int code) {
    if (code == 0)
        return "Clear";
    if (code < 3)
        return "Partly cloudy";
    if (code == 3)
        return "Cloudy";
    if (code < 50)
        return "Fog";
    if (code < 60)
        return "Drizzle";
    if ((code >= 70 && code < 80) || code == 85 || code == 86)
        return "Snow";
    if (code >= 95)
        return "Thunderstorms";
    return "Rain";
}
static void wx_symbol(lv_layer_t* g, int x, int y, int r, int code, lv_color_t ink, lv_color_t bg) {
    const int w = r / 7 + 1;
    if (code == 0) {
        box(g, x - r / 2, y - r / 2, r, r, ink, r);
        box(g, x - r / 2 + w, y - r / 2 + w, r - 2 * w, r - 2 * w, bg, r);
        for (int n = 0; n < 8; n++) {
            float a = n * .78539816f;
            stroke(g, x + int(r * .75f * cosf(a)), y + int(r * .75f * sinf(a)), x + int(r * cosf(a)),
                   y + int(r * sinf(a)), ink, w);
        }
    } else if (code == 71) {
        for (int i = 0; i < 6; ++i) {
            float a = i * 1.04719755f;
            const int dx = lroundf(r * cosf(a)), dy = lroundf(r * sinf(a));
            stroke(g, x, y, x + dx, y + dy, ink, w);
            for (int side = -1; side <= 1; side += 2)
                stroke(g, x + dx * 5 / 8, y + dy * 5 / 8, x + dx * 7 / 8 - side * dy / 4,
                       y + dy * 7 / 8 + side * dx / 4, ink, w);
        }
    } else {
        const bool rain = code >= 50;
        y -= rain ? r / 4 : 0;
        for (int k = 0; k <= w; k += w) {
            auto fill = k ? bg : ink;
            box(g, x - r + k, y - r / 3 + k, 2 * (r - k), r + 1 - 2 * k, fill, r / 2);
            box(g, x - r / 2 + k, y - 2 * r / 3 + k, r + 1 - 2 * k, r + 1 - 2 * k, fill, r);
        }
        if (rain)
            for (int i = -1; i <= 1; ++i)
                stroke(g, x + i * r / 2, y + r * 9 / 10, x + i * r / 2 - r / 9, y + 5 * r / 4, ink, w);
    }
}
static void wx_temp(lv_layer_t* g, int x, int y, int16_t temp, int size, lv_color_t ink, lv_color_t bg) {
    const auto* font = size == 96 ? FONT(96) : size == 30 ? FONT(30) : size == 24 ? FONT(24) : FONT(20);
    char number[12];
    snprintf(number, sizeof(number), "%d", wx_degrees(temp));
    const int w = layout_text_width(font, number), d = size == 96 ? 19 : size == 30 ? 8 : 6;
    word(g, x, y, font, ink, number);
    box(g, x + w + 2, y + size / 5, d, d, ink, d);
    box(g, x + w + 2 + d / 4 + 1, y + size / 5 + d / 4 + 1, d / 2 - 1, d / 2 - 1, bg, d);
}
struct WeatherLine {
    int current, tonight, width;
};
static WeatherLine measure_weather_line() {
    const auto& f = weather_reading();
    auto temperature = [](int16_t t) {
        char number[12];
        snprintf(number, sizeof(number), "%d", wx_degrees(t));
        return layout_text_width(FONT(24), number) + 9;
    };
    const int current = temperature(f.now), tonight = layout_text_width(FONT(20), "tonight");
    return {current, tonight, 36 + current + 26 + tonight + 9 + temperature(f.tonight)};
}
static NightSize weather_line_size() {
    if (weather_age_now() < 0) return {};
    // Include the symbol (rain extends below the cloud) and both text runs.
    return {std::min(NIGHT_WIDTH, measure_weather_line().width), std::max(32, lh(FONT(24)))};
}
static void wx_line(lv_layer_t* g, int y, int center = 240) {
    const auto& f = weather_reading();
    const int age = weather_age_now();
    if (age < 0) return;
    const auto ink = age >= 45 ? V2_DARK_DIM : lv_color_hex(0xc8c6bf);
    const auto line = measure_weather_line();
    const int left = center - std::min(NIGHT_WIDTH, line.width) / 2;
    wx_symbol(g, left + 12, y + 14, 12, f.code, ink, lv_color_black());
    wx_temp(g, left + 36, y, f.now, 24, ink, lv_color_black());
    const int x = left + 36 + line.current;
    box(g, x + 11, y + 13, 4, 4, ink, 2);
    word(g, x + 26, y + 2, FONT(20), ink, "tonight");
    if (line.width > NIGHT_WIDTH)
        word(g, x + 26 + line.tonight + 9, y, FONT(24), ink, "...");
    else
        wx_temp(g, x + 26 + line.tonight + 9, y, f.tonight, 24, ink, lv_color_black());
}
static void wx_format(char (&value)[20], int64_t at, bool hour_only) {
    int64_t header = 0;
    int fmt = 12;
    if (night.on && !offline) {
        header = night.epoch + (millis() - night_base_ms) / 1000 + int64_t(night.utc_off_min) * 60;
        fmt = night.fmt;
    } else if (!offline) {
        ui_clock_local(&header, &fmt);
    }
    struct tm local{};
    strcpy(value, "--");
    if (!weather_local(at, weather_now(), header, local))
        return;
    strftime(value, sizeof(value),
             fmt == 24 ? (hour_only ? "%H" : "%H:%M") : (hour_only ? "%I %p" : "%I:%M %p"), &local);
    if (fmt != 24 && value[0] == '0')
        memmove(value, value + 1, strlen(value));
}
static void wx_clock(lv_layer_t* g, int64_t at, int x, int y, int width, bool hour_only) {
    char value[20];
    wx_format(value, at, hour_only);
    word(g, x, y, FONT(16), THEME_DIM, value, width);
}
static void draw_forecast(lv_event_t* e) {
    auto* g = lv_event_get_layer(e);
    const auto& f = weather_reading();
    const bool dark_clock = night.on || offline;
    const auto text = dark_clock ? lv_color_white() : THEME_TEXT,
               bg = dark_clock ? lv_color_black() : THEME_BG,
               dim = dark_clock ? lv_color_hex(0xc8c6bf) : THEME_DIM;
    const auto ink =
        !dark_clock && f.day && v2_sound_ok() ? lv_color_hex(light() ? 0x346897 : 0x78afd9) : text;
    // Keep the actual clock, meridiem, and seated mascot above the notice.
    const int top = *weather_headline && !dark_clock ? 72 : 0;
    box(g, 0, top, 480, 480 - top, bg);
    char temp[96];
    if (*weather_headline) {
        if (dark_clock) {
            char label[20];
            wx_format(label, weather_now(), false);
            word(g, 30, 21, FONT(26), text, label);
        }
        word(g, 310, 22, FONT(24), dim, "WEATHER");
        bool rain = weather_headline[0] == 'R';
        wx_symbol(g, 240, 170, 51, rain ? 61 : 71, ink, bg);
        const auto* font = layout_text_width(FONT(48), weather_headline) <= 450 ? FONT(48) : FONT(44);
        word(g, 0, 262, font, text, weather_headline, 480);
        char when[20];
        if (rain) {
            wx_format(when, f.rain_until, false);
            char chance[24];
            snprintf(chance, sizeof(chance), "%d%% chance", f.rain_chance);
            if (f.rain_until) {
                snprintf(temp, sizeof(temp), "Until about %s", when);
                const int w = layout_text_width(FONT(24), temp);
                const int x = (480 - w - 20 - layout_text_width(FONT(24), chance)) / 2;
                word(g, x, 330, FONT(24), dim, temp);
                box(g, x + w + 8, 343, 4, 4, dim, 2);
                word(g, x + w + 20, 330, FONT(24), dim, chance);
            } else
                word(g, 0, 330, FONT(24), dim, chance, 480);
        } else {
            wx_format(when, f.low_at, true);
            snprintf(temp, sizeof(temp), "Low of %d", wx_degrees(f.tonight));
            const int w = layout_text_width(FONT(24), temp);
            char suffix[32] = "";
            if (f.low_at)
                snprintf(suffix, sizeof(suffix), "around %s", when);
            const int x = (480 - w - 16 - layout_text_width(FONT(24), suffix)) / 2;
            word(g, x, 330, FONT(24), dim, temp);
            box(g, x + w + 2, 335, 7, 7, dim, 4);
            box(g, x + w + 4, 337, 3, 3, bg, 2);
            word(g, x + w + 16, 330, FONT(24), dim, suffix);
        }
        return;
    }
    wx_symbol(g, 70, 86, 32, f.code, text, bg);
    wx_temp(g, 125, 15, f.now, 96, text, bg);
    snprintf(temp, sizeof(temp), "%s   H %d   L %d", condition(f.code), wx_degrees(f.high),
             wx_degrees(f.low));
    word(g, 34, 131, layout_text_width(FONT(26), temp) > 416 ? FONT(22) : FONT(26), text, temp);
    snprintf(temp, sizeof(temp), "updated %d min ago", weather_age_now());
    word(g, 34, 169, FONT(18), dim, "Home");
    box(g, 96, 179, 4, 4, dim, 2);
    word(g, 108, 169, FONT(18), dim, temp);
    int first = -1, last = -1;
    for (int i = 0; i < 12; i++) {
        const int x = 24 + (i % 6) * 72, y = 202 + i / 6 * 103;
        const auto& h = f.hours[i];
        wx_clock(g, h.at, x, y, 72, true);
        wx_symbol(g, x + 36, y + 37, 11, h.code, text, bg);
        snprintf(temp, sizeof(temp), "%d", wx_degrees(h.tenths));
        wx_temp(g, x + 32 - layout_text_width(FONT(20), temp) / 2, y + 54, h.tenths, 20, text, bg);
        box(g, x + 11, y + 84, 50, 5, THEME_BAR_BG, 3);
        box(g, x + 11, y + 84, h.chance / 2, 5, ink, 3);
        if (h.chance >= 70 && (first < 0 || last + 1 == i)) {
            if (first < 0)
                first = i;
            last = i;
        }
    }
    word(g, 0, 415, FONT(16), dim, "Sunrise", 150);
    word(g, 330, 415, FONT(16), dim, "Sunset", 150);
    wx_clock(g, f.sunrise, 0, 438, 150, false);
    wx_clock(g, f.sunset, 330, 438, 150, false);
    if (first >= 0) {
        word(g, 150, 415, FONT(16), dim, "Rain likely", 180);
        const bool near = f.rain_in > 0 && f.rain_until > f.at;
        wx_clock(g, near ? f.at+60*f.rain_in : f.hours[first].at-3600, 150, 438, 80, !near);
        word(g, 230, 438, FONT(16), dim, "-", 20);
        wx_clock(g, near ? f.rain_until : f.hours[last].at, 250, 438, 80, !near);
    } else
        word(g, 150, 425, FONT(16), dim, "No rain likely", 180);
}
static void draw_header();
static void relayout();
static void close_forecast() {
    const bool notice = *weather_headline;
    if (weather_open) {
        show(forecast_layer, false);
        lv_obj_invalidate(lv_screen_active());
    }
    weather_open = false;
    weather_headline[0] = 0;
    if (notice)
        relayout();
}
static void open_forecast() {
    weather_open = true;
    if(*weather_headline) draw_header();
    weather_opened = millis();
    lv_obj_move_foreground(forecast_layer);
    lv_obj_invalidate(forecast_layer);
    show(forecast_layer, true);
}
bool ui_weather_alert(const char* title) {
    if (!forecast_layer || night.on || weather_open || chats_on || notice_card.shown() || joining || picker_on ||
        startup_visible() || ota_ui_visible() || detail >= 0)
        return false;
    snprintf(weather_headline, sizeof(weather_headline), "%s", title);
    if (!night.on && !offline)
        mascot_header(196, 262);
    open_forecast();
    return true;
}
bool ui_weather_tap(int x, int y) {
    if (weather_open) {
        close_forecast();
        return true;
    }
    if (forecast_layer && !chats_on && detail < 0 && ui_v2_home_ready() && weather_age_now() >= 0 && y >= 8 &&
        y < 68 && x >= header_fit.weather_x - 6 && x <= header_fit.weather_end + 6) {
        open_forecast();
        return true;
    }
    return false;
}
static void weather_step() {
    static int previous_age = -1;
    static int64_t previous_at;
    static int unit = -1;
    const int age = weather_age_now();
    if (weather_open && (age < 0 || joining || picker_on || notice_card.shown() || chats_on ||
                         night.on || (!*weather_headline && offline) || ota_ui_visible() ||
                         millis() - weather_opened >= (*weather_headline ? 8000u : 15000u)))
        close_forecast();
    if (previous_age == age && previous_at == weather_reading().at && unit == weather_settings().celsius)
        return;
    previous_age = age;
    previous_at = weather_reading().at;
    unit = weather_settings().celsius;
    clock_shown[0] = 0;
    if (link_mark)
        lv_obj_invalidate(link_mark);
    if (night.on) night_dirty = true;
    if (offline)
        lv_obj_invalidate(detail_layer);
    if (weather_open)
        lv_obj_invalidate(forecast_layer);
}
