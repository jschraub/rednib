"""Compare readiness panels: python3 checks/claude_readiness.py BASE HEAD OUT."""
import os
import sys
import tempfile
from pathlib import Path

from screenshots import Screen, save, screenshots
from terminal import FRAME, headers, palette_action, receive, session, step


def capture(binary):
    screen = Screen()
    with tempfile.TemporaryDirectory() as root:
        home = Path(root)
        config = home / "config.toml"
        config.write_text("[review]\nagent='claude'\nmodel='sonnet'\n[writing]\nmodel='haiku'\n")
        cli = home / "claude"
        cli.write_text("""#!/bin/sh
case "$*" in
  --version) echo '2.1.3 (Claude Code)' ;;
  --help) echo '--print' ;;
  *) exit 1 ;;
esac
""")
        cli.chmod(0o700)
        with session([binary.resolve(), "--config", config, "--demo"], home) as (fd, _, data):
            headers[fd] = bytearray(data)
            step(fd, b"\r")
            palette_action(fd, b"readiness")
            for _ in range(8):
                screen.update(bytes(headers[fd]))
                headers[fd].clear()
                if "Manual review available" in screen.text():
                    break
                receive(fd, FRAME)
            del headers[fd]
            assert "Manual review available" in screen.text()
            step(fd, b"\x1b")
            os.write(fd, b"q")
    return {"readiness": screen.image()}


if __name__ == "__main__":
    base, head, out = map(Path, sys.argv[1:])
    for name, binary in [("before", base), ("after", head)]:
        save(screenshots(binary, True, capture), out / name)
