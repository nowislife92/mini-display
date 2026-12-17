#pragma once
#include <stdint.h>
#include <stdio.h>

// A delivered chat owns the sheet. A hook often precedes the Orca poll.
// Wait for that poll before showing a question with no matching chat.
struct BoardNotice {
    enum Kind { None, Pending, Question } kind = None;
    char text[128] = {};
    uint32_t since = 0;
    bool shown() const { return kind == Question; }
    void defer(const char* value, uint32_t now) {
        kind = Pending;
        since = now;
        snprintf(text, sizeof(text), "%s", value);
    }
    void clear() { kind = None; text[0] = 0; }
    bool tick(uint32_t now) {
        const uint32_t age = now - since;
        if (kind != None && age >= 120000) clear();
        else if (kind == Pending && age >= 2000) kind = Question;
        else return false;
        return true;
    }
};
