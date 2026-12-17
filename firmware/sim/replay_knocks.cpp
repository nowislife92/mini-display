// c++ -std=c++17 -Isrc sim/replay_knocks.cpp src/{tap_detect,desk_picker}.cpp -o /tmp/replay
// /tmp/replay < serial-capture.txt   (send "trace on", then "trace off")
#include "desk_picker.h"
#include "tap_detect.h"
#include <stdio.h>
int main() {
    char line[256];
    unsigned n=0, prev=0, read=0, lost=0, steps=0;
    TapDetector detector;
    tap_init(&detector,448,tap_tuning_default());
    DeskPicker picker{};
    while (fgets(line,sizeof(line),stdin)) {
        int x,y,z;
        if (sscanf(line,"xyz %u %d %d %d",&n,&x,&y,&z)!=4) continue;
        if (read++ && n != prev+1) lost++;
        prev=n;
        unsigned ms=(unsigned)(n*1000ULL/448);
        desk_pick_tick(&picker,DESK_HERE,ms);
        detector.picking=picker.open;
        TapJolt ev{};
        if (tap_feed(&detector,x*.001f,y*.001f,z*.001f,&ev)) {
            desk_pick_tap(&picker,DESK_HERE,ms);
            steps++;
        }
        if (ev.why) printf("%u %s peak %.3f bg %.4f\n",n,ev.why,ev.peak_g,ev.bg_g);
    }
    printf("%u steps in %u samples (%u gaps)\n",steps,read,lost);
    return lost || !read;
}
