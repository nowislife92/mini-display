#pragma once
#include <lvgl.h>
void mini_start_build(lv_obj_t* screen);
void mini_start_tick(uint32_t now, bool linked, bool data, bool overlay);
void mini_start_preview(const char* mode);
void mini_start_repaint();
void mini_mark(lv_layer_t* g, int top, int size, float progress = 1, float scale = 1, int opacity = 255);

bool startup_finished();
bool startup_visible();
