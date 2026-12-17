"""Pixel checks for the 480 px simulator. Run with the program and a scratch directory."""
import os
from pathlib import Path
import subprocess
import sys

program, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
times = {"session": 2510, "stale": 4000, "fresh": 5400, "overage": 6800}
shots = ",".join(f"{ms}:{out / name}.bmp" for name, ms in times.items())
env = dict(os.environ, SDL_VIDEODRIVER="dummy",
           SIM_SCENARIO=str(Path(__file__).with_name("mini-detail.jsonl")), SIM_SHOTS=shots)
subprocess.run([program], env=env, check=True, timeout=30)


def detail(name):
    # SDL writes a bottom-up, 24-bit BMP. Exclude the moving header.
    image = (out / (name + ".bmp")).read_bytes()
    assert image[:2] == b"BM" and len(image) == 54 + 480 * 480 * 3
    return [image[54 + y * 1440:54 + (y+1) * 1440] for y in range(400)]


assert detail("stale") != detail("fresh"), "A stale reading needs a visible marker"
assert not any(any(row[-16*3:]) for row in detail("overage")), "Overage bar extends beyond its track"
