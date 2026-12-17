#include <unity.h>
#include "depth.h"
void setUp() {}
void tearDown() {}
static void first_and_last_frame() {
    DepthMove intro{Scene::Start,Scene::Home};
    TEST_ASSERT_EQUAL(560,intro.duration());
    auto start=intro.frame(0), end=intro.frame(560);
    TEST_ASSERT_EQUAL(480,start.offset);
    TEST_ASSERT_EQUAL(40,start.radius);
    TEST_ASSERT_EQUAL(1000,start.scale);
    TEST_ASSERT_EQUAL(0,end.offset);
    TEST_ASSERT_EQUAL(0,end.radius);
    TEST_ASSERT_EQUAL(900,end.scale);
    TEST_ASSERT_EQUAL(64,end.light);
    DepthMove chat{Scene::Home,Scene::Chat};
    TEST_ASSERT_EQUAL(36,chat.frame(0).radius);
    TEST_ASSERT_EQUAL(940,chat.frame(500).scale);
    TEST_ASSERT_EQUAL(77,chat.frame(500).light);
    TEST_ASSERT_EQUAL(SHEET_TOP,chat.frame(250).top);
    int last=480;
    for(int t=0;t<=500;t+=8) {
        int y=chat.frame(t).offset;
        TEST_ASSERT_TRUE(y<=last && y>=0);
        last=y;
    }
    DepthMove out{Scene::Detail,Scene::Home,103};
    TEST_ASSERT_EQUAL(103,out.frame(0).offset);
    TEST_ASSERT_EQUAL(SHEET_HEIGHT,out.frame(320).offset);
    TEST_ASSERT_EQUAL(1000,out.frame(320).scale);
    DepthMove clock{Scene::Home,Scene::Clock};
    TEST_ASSERT_EQUAL(40,clock.frame(0).offset);
    TEST_ASSERT_EQUAL(0,clock.frame(0).alpha);
    TEST_ASSERT_EQUAL(256,clock.frame(460).alpha);
    TEST_ASSERT_EQUAL(0,clock.frame(460).light);
}
static void drag_flick_tap_and_hold() {
    Pull p;
    p.start(140,0); p.step(143,10); TEST_ASSERT_TRUE(p.dismiss(100));
    p.start(140,0); p.step(182,500); TEST_ASSERT_FALSE(p.dismiss(520));
    p.start(140,0); p.step(140,500); p.step(160,520); TEST_ASSERT_TRUE(p.dismiss(534));
    p.start(140,0); p.step(242,1400); TEST_ASSERT_TRUE(p.dismiss(1900));
    p.start(140,0); p.step(160,100); TEST_ASSERT_TRUE(p.dismiss(120));
    TEST_ASSERT_FALSE(p.dismiss(230));
    p.start(140,0); p.step(70,200);
    TEST_ASSERT_TRUE(p.offset()<0 && p.offset()>-32);
    TEST_ASSERT_FALSE(p.dismiss(210));
    DepthMove back{Scene::Home,Scene::Chat,p.offset(),true};
    TEST_ASSERT_EQUAL(p.offset(),back.frame(0).offset);
    TEST_ASSERT_EQUAL(0,back.frame(320).offset);
    p.start(70,0xfffffff0u);p.step(92,48);
    TEST_ASSERT_TRUE(p.dismiss(56));
}
int main(int,char**) {
    UNITY_BEGIN();
    RUN_TEST(first_and_last_frame);
    RUN_TEST(drag_flick_tap_and_hold);
    return UNITY_END();
}
