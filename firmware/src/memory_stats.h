#pragma once
#include <stddef.h>
// The caller appends this field to a 500-byte heartbeat. Serial has room
// for full task names. Stack high water marks on ESP-IDF are in bytes.
void memory_begin();
void memory_report();
void memory_fields(char* dest, size_t capacity);
void memory_stage(const char* name);
