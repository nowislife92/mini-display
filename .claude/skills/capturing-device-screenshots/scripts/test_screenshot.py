"""Exercise the same framing as a USB screenshot without a board."""
import io
import unittest

from screenshot import capture


class FakeUSB:
    def __init__(self, *frames):
        self.frames = iter(frames)

    def reset_input_buffer(self):
        self.data = io.BytesIO()

    def write(self, command):
        assert command == b"screenshot\n"
        self.data = io.BytesIO(b"SCREENSHOT_START 2 1 4\r\n" + next(self.frames))
        self.read = self.data.read
        self.readline = self.data.readline

    def flush(self):
        pass


class CaptureTest(unittest.TestCase):
    def test_short_frame_is_discarded(self):
        port = FakeUSB(b"01", b"abcd\r\nSCREENSHOT_END\r\n")
        self.assertEqual((2, 1, b"abcd"), capture(port, 5))

    def test_unexpected_output_in_pixels_is_discarded(self):
        port = FakeUSB(b"01LOG\r\n", b"abcd\r\nSCREENSHOT_END\r\n")
        self.assertEqual((2, 1, b"abcd"), capture(port, 5))

    def test_retry_is_bounded(self):
        with self.assertRaises(SystemExit):
            capture(FakeUSB(b"01", b"02"), 5)


if __name__ == "__main__":
    unittest.main()
