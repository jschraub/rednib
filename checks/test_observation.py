import unittest
from unittest.mock import patch

from terminal import FRAME, completed


class Observation(unittest.TestCase):
    def test_waits_for_complete_frame_and_preserves_unwanted_output(self):
        chunks = [b"Fix2" + FRAME, b"org/ot", b"her" + FRAME[:2], FRAME[2:]]
        with patch("terminal.select.select", return_value=([7], [], [])), \
             patch("terminal.os.read", side_effect=chunks):
            data = completed(7, FRAME, lambda frame: b"org/other" in frame)
        self.assertEqual(data, FRAME + b"".join(chunks))

    def test_unrelated_repaints_cannot_extend_deadline(self):
        with patch("terminal.time.monotonic", side_effect=[0, 1, 6]), \
             patch("terminal.select.select", return_value=([7], [], [])), \
             patch("terminal.os.read", return_value=FRAME):
            with self.assertRaisesRegex(AssertionError, "expected terminal state"):
                completed(7, FRAME, lambda frame: b"Diff" in frame)
