import contextlib
import io
from pathlib import Path
import tempfile
import unittest

from coverage import changed, report
from unittest.mock import patch


class Coverage(unittest.TestCase):
    def test_diff_counts_additions_and_replacements_only(self):
        with patch("coverage.output", return_value="""+++ b/crates/core/src/lib.rs
@@ -1 +1 @@
@@ -4,2 +3,0 @@
@@ -7,0 +6,3 @@
"""):
            self.assertEqual(changed("base"), {Path("crates/core/src/lib.rs"): {1, 6, 7, 8}})

    def test_missed_line_after_ignored_fixture_fails(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "lib.rs"
            path.write_text("""#[test]
#[ignore = "needs live access"]
fn live() {
    connect();
}
fn check() {
    validate();
}
""")
            with contextlib.redirect_stdout(io.StringIO()) as messages:
                counts = {path: {4: 0, 6: 1, 7: 0}}
                self.assertEqual(report({path: {4, 6, 7}}, counts), 1)
                self.assertIn("7: validate();", messages.getvalue())
                self.assertEqual(report({path: {4, 6}}, counts), 0)
