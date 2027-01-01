import unittest
from pathlib import Path
from unittest.mock import patch

from screenshots import BG, CW, FRAME, Screen, capture, screenshots


class Capture(unittest.TestCase):
    def test_unexpected_screen_stops_capture(self):
        with patch("screenshots.session") as session:
            session.return_value.__enter__.return_value = (None, None, b"Wrong view" + FRAME)
            with self.assertRaisesRegex(RuntimeError, "inbox: missing"):
                capture(Path("rednib"))

    def test_verify_detects_changed_pixels(self):
        screen = Screen()
        blank = screen.image()
        screen.update(b"X" + FRAME)
        with patch("screenshots.capture", side_effect=[{"diff": blank}, {"diff": screen.image()}]):
            with self.assertRaisesRegex(RuntimeError, "Unstable capture: diff"):
                screenshots(Path("rednib"), True)

    def test_partial_repaint_preserves_color_and_waits_for_complete_utf8(self):
        screen = Screen()
        screen.update(b"\x1b[48;2;66;66;66mA\x1b[49mB" + FRAME + b"\x1b[1;2H\xe2")
        self.assertTrue(screen.text().startswith("AB"))
        screen.update(b"\x96\xb6" + FRAME)
        self.assertTrue(screen.text().startswith("A▶"))
        image = screen.image()
        self.assertEqual(image.getpixel((0, 0)), (66, 66, 66))
        self.assertEqual(image.getpixel((CW, 0)), BG)

    def test_unknown_controls_fail_instead_of_drawing_a_misleading_image(self):
        with self.assertRaisesRegex(ValueError, "Unsupported terminal control"):
            Screen().update(b"\x1b[3A" + FRAME)

    def test_clear_and_reset_remove_old_content_and_attributes(self):
        screen = Screen()
        screen.update(b"\x1b[1;3;4;38;5;1mOld" + FRAME)
        screen.update(b"\x1b[2J\x1b[1;1H\x1b[0mX" + FRAME)
        self.assertEqual(screen.cells, {(0, 0): ("X", {})})
