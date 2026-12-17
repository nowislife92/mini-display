"""Exercise real LVGL pointer events on the same 480 px scene as the board."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys

program, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
frames = [json.loads(x) for x in Path(__file__).with_name("mini-type.jsonl").read_text().splitlines()]
host, sim = socket.socketpair()
host.settimeout(10)
stream = host.makefile("rb")
trace = out / "tile-trace.log"
with trace.open("w") as log:
    process = subprocess.Popen([program], env=dict(os.environ, SDL_VIDEODRIVER="dummy", SIM_CTRL_FD=str(sim.fileno())),
                               pass_fds=(sim.fileno(),), stdout=log, stderr=log)
sim.close()

def send(line):
    host.sendall((line+"\n").encode())
    reply = stream.readline().decode()
    assert reply.startswith(("ok", "frame")), (line, reply)
    return reply

def wait(ms):
    send(f"advance {ms}")

def tap(x,y):
    for state in (1,0):
        send(f"touch {x} {y} {state}")
        wait(90)

def shot(name=None):
    *_, n = send("frame").split()
    data = stream.read(int(n))
    assert len(data) == 480*480*2
    if not name:
        return data[480*2*78:]
    rgb = bytearray()
    for p in memoryview(data).cast("H"):
        rgb.extend(((p >> 11)*255//31, ((p>>5)&63)*255//63, (p&31)*255//31))
    (out/(name+".ppm")).write_bytes(b"P6\n480 480\n255\n"+rgb)
    return data[480*2*78:]

def write(payload):
    send("payload "+json.dumps(payload, separators=(",",":")))
    wait(140)

try:
    send("hello")
    send("cmd touch trace")
    wait(240)
    tap(100,160)
    send("link 1")
    write(frames[0])
    write(frames[1])
    write(frames[2])
    wait(1760)
    tap(340,160)
    wait(1500)
    # The hand-picked state colours survive quantisation to RGB565. Find
    # the actual dot on the glass, separate from the clock and Clawd.
    def indicator(name, rect, rgb, header=False):
        shot(name)
        pixels = (out/(name+".ppm")).read_bytes().split(b"255\n", 1)[1]
        x1,y1,x2,y2=rect
        dots, text = [], []
        for y in range(y1,y2):
            for x in range(x1,x2):
                i = (y*480+x)*3
                pixel = pixels[i:i+3]
                if all(abs(left-right) < 10 for left,right in zip(pixel,rgb)):
                    dots.append((x,y))
                if min(pixel)>210:
                    text.append((x,y))
        if header:
            # Grey anti-aliased edges of the word also match the Away colour.
            first = min(x for x,y in text)
            dots = [(x,y) for x,y in dots if x < first - 3]
        assert len(dots) >= 115, f"missing coloured dot on {name}"
        if header:
            assert max(x for x,y in dots)-min(x for x,y in dots) == 13
            assert min(x for x,y in dots) >= 326
            assert 9 <= min(x for x,y in text)-max(x for x,y in dots) <= 15
            assert 443 <= max(x for x,y in text) <= 448
            assert 39 <= sum(y for x,y in dots)/len(dots) <= 42

    green = (159,191,122)
    amber = (224,164,88)
    for state,rgb in (("here",green), ("phone",amber), ("away",(143,141,136))):
        send("cmd preview desk-" + state)
        wait(260)
        indicator(state, (326,22,448,60), rgb, True)
    send("cmd preview status")
    wait(340)
    indicator("desk-confirm", (0, 14, 230, 63), amber)
    wait(1800)
    send("cmd preview picker")
    wait(330)
    indicator("picker", (34, 196, 61, 224), amber)
    send("cmd preview offline")
    wait(720)
    indicator("away-clock", (120,344,360,395), green)
    send("cmd preview clear")
    wait(700)
    write({"nc": {"on": 1, "t": 1797296640, "z": -300, "f": 12, "s": 0, "q": 1}})
    wait(690)
    indicator("clock", (120, 390, 360, 460), green)
    write({"nc": {"on": 0}})
    wait(700)
    expected=[]
    for n in (4,3,2):
        entries=frames[2]["ma"][:n]
        write({"ma":entries})
        wait(500)
        shot(f"home-{n}")
        height = 129 if n==3 else 194
        for i,row in enumerate(entries):
            x=130+220*(i%2) if n==4 else 240
            y=76+height*(i//2 if n==4 else i)+height//2
            tap(x,y)
            expected.append(row["n"])
            wait(540)
            shot(f"detail-{n}-{i}")
            tap(x,y)
            wait(370)
    # A short, slow pull returns to the same detail. Longer pulls and
    # quick flicks dismiss. A chat arriving during a detail retargets it.
    write({"ma":frames[2]["ma"]})
    wait(400)
    home = shot("idle")
    def drag(dy, hold):
        send("touch 180 130 1")
        wait(64)
        send(f"touch 180 {130+dy} 1")
        wait(hold)
        send(f"touch 180 {130+dy} 0")
        wait(420)
    def check_header_only(initial):
        # A lurk trip can take several seconds to reach the screen edge.
        send("cmd clawd lurk")
        for _ in range(26):
            wait(500)
            assert shot() == initial, "Clawd overlapped a sheet"
    tap(130,173)
    wait(540)
    body = shot("before-drag")
    assert body != home
    check_header_only(body)
    drag(35, 190)
    assert shot("short-pull") == body
    drag(-42, 130)
    assert shot("up-pull") == body
    drag(129, 190)
    assert shot("long-pull") == home
    tap(130,173)
    wait(540)
    drag(30, 40)
    assert shot("flick") == home
    tap(130,173)
    write({"wc":{"r":1,"n":1,"c":[["deadbeef","Mini Display","main","Board review","","MD","505048"]]}})
    wait(600)
    chat=shot("retarget")
    assert chat != home and chat != body
    check_header_only(chat)
    drag(35,190)
    assert shot("chat-return") == chat
    # A newer question must not be dismissed by a swipe over the old one.
    send("touch 180 110 1")
    wait(40)
    send("touch 180 290 1")
    wait(50)
    write({"wc":{"r":2,"n":1,"c":[["12345678","Mini Display","main","New question","","MD","505048"]]}})
    send("touch 180 290 0")
    wait(620)
    replacement = shot("chat-replacement")
    assert replacement != home and replacement != chat, "hid a new chat during a swipe"
    drag(168,180)
    # A returning mascot can cross the right edge. Check the tile text
    # and the actual hide receipts rather than comparing its animation.
    restored = shot("chat-dismiss")
    assert all(restored[y*960:y*960+360] == home[y*960:y*960+360] for y in range(380))
    expected.extend(["Personal"]*3)
    send("button boot 1")
    send("button secondary 1")
    wait(10300)
    shot("confirm")
    send("button boot 0")
    send("button secondary 0")
    wait(30500)
    shot("timeout")
    send("quit")
    process.wait(timeout=5)
finally:
    if process.poll() is None:
        process.kill()
        process.wait(timeout=5)
hidden = [s for s in trace.read_text().splitlines() if '[sim] TX {"hide"' in s]
assert len(hidden) == 1 and '12345678' in hidden[0], hidden
actual=[s.split(" account=")[-1] for s in trace.read_text().splitlines() if "touch trace x=" in s]
assert actual==expected,(actual,expected)
print("Desk colours, all tiles, startup and Clawd guards, short, long, upward and flick gestures, and retarget passed.")
