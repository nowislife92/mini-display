#pragma once

// The CST9220 already reports CO5300 glass coordinates. SensorLib's swap
// followed by an X mirror added a clockwise turn (480-y,x) and lost an
// edge pixel. Leave the panel frame intact. Only glass_to_screen rotates.
template<class Driver>
inline void configure_touch_frame(Driver& touch) {
    touch.setSwapXY(false);
    touch.setMirrorXY(false, false);
}
