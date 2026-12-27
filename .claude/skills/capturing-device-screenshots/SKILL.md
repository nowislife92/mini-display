---
name: capturing-device-screenshots
description: Captures a connected Mini Display board's screen as a PNG over USB serial, with the bundled screenshot.py (the firmware's `screenshot` framebuffer dump, decoded). Use when asked to screenshot a board or the device, to check UI on real hardware.
---

# Capturing device screenshots

```bash
python3 ${CLAUDE_SKILL_DIR}/scripts/screenshot.py /path/out.png
```

Then Read the PNG. It's sized to the panel (480×480 on the AMOLED-2.16) and
takes about 2 s. Write it outside the repo.

- **Port**: the only `/dev/cu.usbmodem*` attached; pass
  `--port` when there are several. Close any `pio device monitor` first, it
  holds the port. Opening the port doesn't reset the board.
- **pyserial missing**: run it with `~/.platformio/penv/bin/python`.
- **A specific state**: force it over serial first (`clawd show`, `clawd
  attention`, … via the `flashing-and-probing-boards` skill), then capture.

Device captures show what the firmware drew, not the panel's colours or
offsets; a photo is still the proof for those.
