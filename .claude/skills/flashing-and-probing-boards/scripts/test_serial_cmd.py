"""Exercise the probe after an interrupted response without touching hardware."""
import io
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import serial_cmd


class Port:
    def __init__(self, replies):
        self.replies = iter(replies)
        self.writes = []

    def write(self, data):
        self.writes.append(data.strip())

    def readline(self):
        return next(self.replies, b"")

    def reset_input_buffer(self):
        pass

    def flush(self):
        pass

    def close(self):
        pass


class ProbeTest(unittest.TestCase):
    def run_probe(self, command, *responses):
        self.port = Port(responses)
        args = ["serial_cmd.py", "--port", "test", "--quiet-ms", "100", "--timeout", "1", command]
        ticks = (n / 20 for n in range(40))
        with patch("sys.argv", args), patch.object(serial_cmd.serial, "Serial", return_value=self.port), \
                patch.object(serial_cmd.time, "monotonic", side_effect=ticks), redirect_stdout(io.StringIO()) as out:
            serial_cmd.main()
        return out.getvalue()

    def test_stalled_info_is_retried(self):
        self.run_probe("info", b"", b"", b"", b'{"env":"board"}\r\n')
        self.assertEqual(self.port.writes, [b"info", b"info"])

    def test_boot_log_does_not_count_as_an_identity_reply(self):
        result = self.run_probe("info", b"Connected\r\n", b"", b"", b'{"env":', b'"board"}\n')
        self.assertIn('{"env":"board"}', result)
        self.assertEqual(self.port.writes, [b"info", b"info"])

    def test_info_retries_are_bounded(self):
        with self.assertRaises(SystemExit):
            self.run_probe("info")
        self.assertEqual(self.port.writes, [b"info"] * 4)

    def test_other_commands_are_never_replayed(self):
        with self.assertRaises(SystemExit):
            self.run_probe("preview clear")
        self.assertEqual(self.port.writes, [b"preview clear"])

    def test_quiet_after_complete_info_does_not_retry(self):
        result = self.run_probe("info", b'{"env":"board"}\r\n')
        self.assertIn('"env"', result)
        self.assertEqual(self.port.writes, [b"info"])
