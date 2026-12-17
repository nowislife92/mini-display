#pragma once
#include "data.h"
void ui_init();
void ui_update(const UsageData* data);
void ui_apply_theme();
bool ui_meters_live();
bool ui_clock_text(char hm[6],char ampm[3]);
bool ui_clock_local(int64_t* epoch_local,int* fmt);
