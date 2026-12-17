"""T1 covers the card area while the untouched tiles remain visible."""
import os
from pathlib import Path
import subprocess
import sys

program, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
times = {"bright": 3150, "closing": 3930, "restored": 4340}
shots = ",".join(f"{ms}:{out / name}.bmp" for name, ms in times.items())
env = dict(os.environ, SDL_VIDEODRIVER="dummy", SIM_CMDS="2500:pwr",
           SIM_SCENARIO=str(Path(__file__).with_name("mini-display.jsonl")), SIM_SHOTS=shots)
subprocess.run([program], env=env, check=True, timeout=20)


def region(name, x, y, width, height):
    image = (out / (name + ".bmp")).read_bytes()
    assert image[:2] == b"BM" and len(image) == 54 + 480 * 480 * 3
    return b"".join(image[start:start + 3 * width]
                    for j in range(y, y + height)
                    for start in [54 + (479 - j) * 1440 + 3 * x])


for frame in ["bright", "closing"]:
    tiles = region(frame, 20, 85, 440, 194)
    assert any(tiles) and tiles == region("restored", 20, 85, 440, 194), "T1 obscured the tiles"
    assert not any(region(frame, 86, 315, 300, 10)), "The underlying tiles bleed through the card"
    assert any(region(frame, 85, 400, 305, 10)), "Brightness steps missing"
assert region("bright", 75, 311, 330, 119) != region("restored", 75, 311, 330, 119)
