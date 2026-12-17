#include "desk_picker.h"

#include <string.h>

DeskWord desk_word_parse(const char* s) {
    if (!s) return DESK_NONE;
    if (!strcmp(s, "here")) return DESK_HERE;
    if (!strcmp(s, "phone")) return DESK_PHONE;
    if (!strcmp(s, "away")) return DESK_AWAY;
    return DESK_NONE;
}

const char* desk_word_name(DeskWord w) {
    switch (w) {
    case DESK_HERE: return "here";
    case DESK_PHONE: return "phone";
    case DESK_AWAY: return "away";
    default: return "";
    }
}

PickTap desk_pick_tap(DeskPicker* p, DeskWord confirmed, uint32_t now) {
    if (!p->open) {
        if (confirmed == DESK_NONE) return PickTap::REFUSED;
        p->open = true;
        p->original = confirmed;
        p->shown = confirmed;
        p->last_tap_ms = now;
        return PickTap::OPENED;
    }
    p->shown = (DeskWord)((p->shown + 1) % 3);
    p->last_tap_ms = now;
    return PickTap::MOVED;
}

DeskWord desk_pick_tick(DeskPicker* p, DeskWord confirmed, uint32_t now) {
    if (!p->open) return DESK_NONE;
    if (confirmed == DESK_NONE) {
        desk_pick_cancel(p);
        return DESK_NONE;
    }
    if (desk_pick_left(p, now) != 0) return DESK_NONE;
    const DeskWord pick = p->shown;
    const DeskWord from = p->original;
    desk_pick_cancel(p);
    return (pick != from && pick != confirmed) ? pick : DESK_NONE;
}

void desk_pick_cancel(DeskPicker* p) {
    *p = DeskPicker{};
    p->original = DESK_NONE;
    p->shown = DESK_NONE;
}

uint32_t desk_pick_left(const DeskPicker* p, uint32_t now) {
    if (!p->open) return 0;
    const uint32_t gone = now - p->last_tap_ms;
    return gone >= DESK_PICK_MS ? 0 : DESK_PICK_MS - gone;
}

bool desk_pick_touch(DeskPicker* p, int x, int y, uint32_t now) {
    if (!p->open || x < 26 || x >= 454 || y < 99 || y >= 315) return false;
    p->shown = (DeskWord)((y - 99) / 72);
    p->last_tap_ms = now;
    return true;
}
