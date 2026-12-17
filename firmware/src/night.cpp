#include "night.h"

#include <math.h>
#include <stdio.h>

NightState night_from_app(NightState s, bool app_on) {
    const bool change = !s.app_known || app_on != s.app_on;
    s.app_known = true;
    s.app_on = app_on;
    if (change || !s.manual) {
        s.on = app_on;
        s.manual = false;
    }
    return s;
}

NightState night_toggle(NightState s) {
    s.on = !s.on;
    s.manual = true;
    return s;
}

// A slow Lissajous walk: two sines with periods of 37 and 53 steps, so the
// path takes hours to repeat and each step moves a pixel or two.
void night_drift(uint32_t minute, int16_t* dx, int16_t* dy) {
    const double step = (double)(minute / NIGHT_DRIFT_MIN);
    const double two_pi = 6.283185307179586;
    *dx = (int16_t)lround(NIGHT_DRIFT_PX * sin(two_pi * fmod(step, 37.0) / 37.0));
    *dy = (int16_t)lround(NIGHT_DRIFT_PX * sin(two_pi * fmod(step, 53.0) / 53.0));
}

// Days since 1970-01-01 to a civil date (proleptic Gregorian).
static void civil_from_days(int64_t z, int* y, unsigned* m, unsigned* d) {
    z += 719468;
    const int64_t era = (z >= 0 ? z : z - 146096) / 146097;
    const unsigned doe = (unsigned)(z - era * 146097);
    const unsigned yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    const unsigned doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    const unsigned mp = (5 * doy + 2) / 153;
    *d = doy - (153 * mp + 2) / 5 + 1;
    *m = mp < 10 ? mp + 3 : mp - 9;
    *y = (int)(yoe + era * 400 + (*m <= 2));
}

void night_format(int64_t epoch_utc, int16_t utc_off_min, uint8_t fmt,
                  char hhmm[6], char ampm[3], char (&date)[NIGHT_DATE_SIZE]) {
    static const char* const DAYS[] = {"Sunday", "Monday", "Tuesday", "Wednesday",
                                       "Thursday", "Friday", "Saturday"};
    static const char* const MONTHS[] = {"January", "February", "March", "April", "May", "June",
                                         "July", "August", "September", "October", "November", "December"};
    const int64_t local = epoch_utc + (int64_t)utc_off_min * 60;
    int64_t days = local / 86400, secs = local % 86400;
    if (secs < 0) { secs += 86400; days--; }
    const int hour = (int)(secs / 3600), minute = (int)(secs % 3600 / 60);
    if (fmt == 24) {
        snprintf(hhmm, 6, "%02d:%02d", hour, minute);
        ampm[0] = '\0';
    } else {
        const int h12 = hour % 12 == 0 ? 12 : hour % 12;
        snprintf(hhmm, 6, "%d:%02d", h12, minute);
        snprintf(ampm, 3, "%s", hour < 12 ? "AM" : "PM");
    }
    int y;
    unsigned m, d;
    civil_from_days(days, &y, &m, &d);
    const int wd = (int)(((days % 7) + 7 + 4) % 7);   // 1970-01-01 was a Thursday
    snprintf(date, sizeof(date), "%s, %s %u", DAYS[wd], MONTHS[m - 1], d);
}

uint8_t bright_level(bool night, uint8_t idx) {
    (void)night;   // one scale for both; each mode keeps its own step
    static const uint8_t LEVELS[BRIGHT_LEVELS] = { 10, 16, 24, 36, 52, 72, 100, 140, 190, 255 };
    if (idx >= BRIGHT_LEVELS) idx = BRIGHT_LEVELS - 1;
    return LEVELS[idx];
}
