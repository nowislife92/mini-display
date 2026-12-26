"""Unit tests for the release tooling in tools/ci/. Stdlib only:

    python3 -m unittest discover -s tools/ci/tests -v
"""

import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CI = Path(__file__).resolve().parents[1]
REPO = CI.parents[1]
sys.path.insert(0, str(CI))

import merge_firmware  # noqa: E402
import restore_pio_build_scripts  # noqa: E402


def run(script: str, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, str(CI / script), *args],
                          capture_output=True, text=True)


class MergeFirmwareTest(unittest.TestCase):
    def test_chip_comes_from_the_bootloader_extended_header(self):
        with tempfile.TemporaryDirectory() as d:
            for chip_id, name in [(0x0009, "esp32s3"), (0x000D, "esp32c6")]:
                header = bytearray(24)
                header[0] = 0xE9
                struct.pack_into("<H", header, 12, chip_id)
                p = Path(d) / f"{name}.bin"
                p.write_bytes(bytes(header))
                self.assertEqual(merge_firmware.chip_from_bootloader(p), name)

    def test_non_image_bootloader_is_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "junk.bin"
            p.write_bytes(b"\0" * 24)
            with self.assertRaises(ValueError):
                merge_firmware.chip_from_bootloader(p)

    def test_app_offset_is_the_first_app_partition(self):
        def entry(ptype, subtype, offset, size, label):
            return struct.pack("<HBBII16sI", 0x50AA, ptype, subtype, offset, size,
                               label.encode(), 0)
        table = (entry(1, 2, 0x9000, 0x5000, "nvs")
                 + entry(1, 0, 0xE000, 0x2000, "otadata")
                 + entry(0, 0x10, 0x10000, 0x640000, "app0")
                 + entry(0, 0x11, 0x650000, 0x640000, "app1")
                 + b"\xeb\xeb" + b"\xff" * 14 + b"\0" * 16  # md5 entry
                 + b"\xff" * 32)
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "partitions.bin"
            p.write_bytes(table)
            self.assertEqual(merge_firmware.app_offset_from_partitions(p), 0x10000)

    def test_frequency_is_normalized_like_the_platform(self):
        self.assertEqual(merge_firmware.normalize_freq("80000000L"), "80m")
        self.assertEqual(merge_firmware.normalize_freq(40000000), "40m")


class RestorePioBuildScriptsTest(unittest.TestCase):
    def test_backup_replaces_the_edited_build_script(self):
        with tempfile.TemporaryDirectory() as d:
            mcu = Path(d) / "framework-arduinoespressif32-libs" / "esp32"
            mcu.mkdir(parents=True)
            (mcu / "pioarduino-build.py").write_text("edited")
            (mcu / "pioarduino-build.py.esp32").write_text("original")
            self.assertEqual(restore_pio_build_scripts.restore(Path(d)),
                             [mcu / "pioarduino-build.py"])
            self.assertEqual((mcu / "pioarduino-build.py").read_text(), "original")
            self.assertFalse((mcu / "pioarduino-build.py.esp32").exists())

    def test_a_second_installed_version_is_restored_too(self):
        with tempfile.TemporaryDirectory() as d:
            mcu = Path(d) / "framework-arduinoespressif32-libs@5.5.4" / "esp32"
            mcu.mkdir(parents=True)
            (mcu / "pioarduino-build.py").write_text("edited")
            (mcu / "pioarduino-build.py.esp32").write_text("original")
            self.assertEqual(restore_pio_build_scripts.restore(Path(d)),
                             [mcu / "pioarduino-build.py"])
            self.assertEqual((mcu / "pioarduino-build.py").read_text(), "original")

    def test_only_the_platforms_backup_name_counts(self):
        with tempfile.TemporaryDirectory() as d:
            mcu = Path(d) / "framework-arduinoespressif32-libs" / "esp32s3"
            mcu.mkdir(parents=True)
            (mcu / "pioarduino-build.py").write_text("original")
            (mcu / "pioarduino-build.py.bak").write_text("someone's copy")
            self.assertEqual(restore_pio_build_scripts.restore(Path(d)), [])
            self.assertEqual((mcu / "pioarduino-build.py").read_text(), "original")
            self.assertTrue((mcu / "pioarduino-build.py.bak").exists())

    def test_untouched_packages_are_left_alone(self):
        with tempfile.TemporaryDirectory() as d:
            mcu = Path(d) / "framework-arduinoespressif32-libs" / "esp32s3"
            mcu.mkdir(parents=True)
            (mcu / "pioarduino-build.py").write_text("original")
            self.assertEqual(restore_pio_build_scripts.restore(Path(d)), [])
            self.assertEqual((mcu / "pioarduino-build.py").read_text(), "original")
            self.assertEqual(restore_pio_build_scripts.restore(Path(d) / "missing"), [])


class HardwareEnvsTest(unittest.TestCase):
    def test_native_envs_are_excluded_from_the_hardware_matrix(self):
        ini = ("[env:board_a]\nplatform = https://x/p.zip ; comment\nboard = esp32-s3-devkitc-1\n\n"
               "[env:sim]\nplatform = native\n\n"
               "[env:test_native]\nplatform = native\n")
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "platformio.ini"
            p.write_text(ini)
            self.assertEqual(json.loads(run("hardware_envs.py", "--ini", str(p)).stdout),
                             ["board_a"])
            self.assertEqual(json.loads(run("hardware_envs.py", "--ini", str(p), "--native").stdout),
                             ["sim", "test_native"])
            self.assertEqual(json.loads(run("hardware_envs.py", "--ini", str(p), "--matrix").stdout),
                             [{"env": "board_a", "board": "esp32-s3-devkitc-1"}])


if __name__ == "__main__":
    unittest.main()
