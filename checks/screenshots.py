"""Capture RedNib's demo PTY. Render only the cursor and style codes RedNib emits."""
import argparse
import os
from pathlib import Path
import re
import tempfile
import time
import unicodedata

from PIL import Image, ImageDraw, ImageFont

from terminal import DOWN, FRAME, receive, session, step, gitlab_fixture, completed, header


WIDTH, HEIGHT = 120, 36
CW, CH = 10, 20
BG, FG = (24, 24, 24), (230, 230, 230)
PALETTE = [
    (20, 20, 20), (247, 107, 119), (126, 205, 138), (240, 193, 106),
    (118, 164, 255), (227, 135, 232), (111, 204, 214), FG,
    (126, 126, 126), (255, 145, 145), (147, 230, 159), (255, 218, 132),
    (154, 192, 255), (248, 166, 252), (148, 235, 241), (255, 255, 255),
]


def style(codes, attrs):
    params = iter(map(int, codes.split(";")))
    for code in params:
        if code == 0:
            attrs.clear()
        elif code in (1, 2, 3, 4, 7):
            attrs[code] = True
        elif code in (22, 23, 24, 27):
            attrs.pop(code - 20, None)
            if code == 22:
                attrs.pop(1, None)
        elif code in (39, 49, 59):
            attrs.pop(code - 1, None)
        elif code in (38, 48):
            mode = next(params)
            if mode == 5:
                attrs[code] = PALETTE[next(params)]
            elif mode == 2:
                attrs[code] = (next(params), next(params), next(params))
            else:
                raise ValueError(f"Unsupported color mode {mode}")
        else:
            raise ValueError(f"Unsupported style {code}")


class Screen:
    def __init__(self):
        self.cells = {}
        self.attrs = {}
        self.x = self.y = 0
        self.pending = b""

    def update(self, data):
        # A PTY read can include part of the next repaint, even half a glyph.
        complete, marker, self.pending = (self.pending + data).rpartition(FRAME)
        if not marker:
            return
        for part in re.split(r"(\x1b\[[0-?]*[ -/]*[@-~])", complete.decode()):
            if part.startswith("\x1b["):
                if part.endswith("H"):
                    self.y, self.x = (int(v)-1 for v in part[2:-1].split(";"))
                elif part.endswith("m"):
                    style(part[2:-1], self.attrs)
                elif part == "\x1b[2J":
                    self.cells.clear()
                elif not re.fullmatch(r"\x1b\[\?\d+[hl]", part):
                    raise ValueError(f"Unsupported terminal control {part!r}")
                continue
            for char in part:
                if not char.isprintable() or not (0 <= self.x < WIDTH and 0 <= self.y < HEIGHT):
                    raise ValueError(f"Unexpected terminal text at {self.x},{self.y}: {char!r}")
                self.cells[self.x, self.y] = (char, self.attrs.copy())
                self.x += 2 if unicodedata.east_asian_width(char) in "WF" else 1

    def text(self):
        return "\n".join("".join(self.cells.get((x, y), (" ",))[0] for x in range(WIDTH))
                         for y in range(HEIGHT))

    def image(self):
        fonts = [ImageFont.truetype(f"DejaVuSansMono{suffix}.ttf", 16)
                 for suffix in ("", "-Bold", "-Oblique", "-BoldOblique")]
        image = Image.new("RGB", (WIDTH * CW, HEIGHT * CH), BG)
        draw = ImageDraw.Draw(image)
        for (col, row), (_, attrs) in self.cells.items():
            bg = attrs.get(38, FG) if 7 in attrs else attrs.get(48, BG)
            x, y = col * CW, row * CH
            draw.rectangle((x, y, x+CW-1, y+CH-1), fill=bg)
        for (col, row), (char, attrs) in self.cells.items():
            fg = attrs.get(48, BG) if 7 in attrs else attrs.get(38, FG)
            if 2 in attrs:
                fg = tuple((a+b)//2 for a, b in zip(fg, BG))
            x, y = col * CW, row * CH
            font = fonts[(1 in attrs) + 2 * (3 in attrs)]
            draw.text((x, y+16), char, fill=fg, font=font, anchor="ls")
            if 4 in attrs:
                draw.line((x, y+18, x+CW-1, y+18), fill=fg)
        return image


def light(binary):
    from terminal import config
    with tempfile.TemporaryDirectory() as home:
        config(Path(home), 'theme="light"\n')
        with session([binary.resolve(), "--demo"], Path(home)) as (fd, _, data):
            screen = Screen()
            screen.update(data)
            screen.update(step(fd, b"\r"))
            assert "Commands" in screen.text()
            os.write(fd, b"q")
            return {"light-review": screen.image()}


def capture(binary):
    screen = Screen()
    images = {}

    def snapshot(name, *expected):
        for label in expected:
            if label not in screen.text():
                raise RuntimeError(f"{name}: missing {label!r}\n{screen.text()}")
        images[name] = screen.image()

    with tempfile.TemporaryDirectory() as home, session([binary.resolve(), "--demo"], Path(home)) as (fd, _, data):
        def keys(*sequence):
            for key in sequence:
                screen.update(step(fd, key))

        screen.update(data)
        snapshot("inbox", "#418", "Synthetic workspace", "Agent review")
        keys(b"\x10")
        snapshot("commands", "Search by command", "Cancel")
        keys(b"\x1b", b" ", DOWN, b" ")
        snapshot("selection", "[x] #418", "[x] #407", "2 selected")
        keys(b"A")
        snapshot("batch", "2 of 2 selected reviews eligible")
        keys(b"\r")
        deadline = time.monotonic() + 8
        while screen.text().count("2 findings") < 2 and time.monotonic() < deadline:
            screen.update(receive(fd, FRAME))
        if screen.text().count("2 findings") != 2:
            raise RuntimeError("Expected both reviews to finish")
        snapshot("results", "2 findings", "Findings")
        keys(b"\r")
        snapshot("diff", "src/sync.rs", "Missing input case is untested")
        keys(DOWN, b"\r")
        snapshot("finding", "Findings 1", "Evidence", "Proposed remedy")
        keys(b"\x1b", b"D")
        snapshot("split", "Before", "After", "verified_bytes")
        keys(b"O")
        snapshot("assessment", "Review findings", "Finding 2/2")
        keys(b"\x1b")
        os.write(fd, b"q")
    return images


def gitlab(binary, open_diff=False, threads=False, submission=False):
    screen = Screen()
    with tempfile.TemporaryDirectory() as home:
        gitlab_fixture(Path(home))
        with session([binary.resolve(), "--config", ".config/rednib/config.toml"], Path(home)) as (fd, _, data):
            if "unknown field" not in header(data, target=2):
                data = completed(fd, data, lambda d: "editor  !42" in header(d, target=3))
                if open_diff:
                    data += step(fd, b"\r")
                    data = completed(fd, data, lambda d: b"jump(line)" in d or "pinned diff unavailable" in header(d, target=2))
            if threads:
                for key in (b"\x10", *map(lambda ch: bytes([ch]), b"threads"), b"\r"):
                    data += step(fd, key)
                data = completed(fd, data, lambda d: b"Select thread" in d or b"42#note_2" in d or "Refresh failed" in header(d, target=2))
            if submission:
                for key in (DOWN, b"c", b"\x1b[200~Please cover the empty file case.\x1b[201~", b"\x13", b"P"):
                    data += step(fd, key)
                data = completed(fd, data, lambda d: "Discussions updated" in header(d, target=2))
                if submission == "ready":
                    for key in (b"\x10", *map(lambda ch: bytes([ch]), b"comment only"), b"\r"):
                        data += step(fd, key)
                if submission == "single":
                    for key in (*map(lambda ch: bytes([ch]), b":post 1"), b"\r"):
                        data += step(fd, key)
                    data = completed(fd, data, lambda d: "Discussions updated" in header(d, target=2))
            screen.update(data)
            if threads or submission:
                step(fd,b"\x1b")
            os.write(fd, b"q")
    return {"gitlab": screen.image()}


def skill_sources(binary):
    from installed import recording_host, service
    from terminal import config, headers, palette_action, paste
    screen = Screen()
    with tempfile.TemporaryDirectory() as directory, recording_host("agent") as host:
        home = Path(directory)
        config(home, '[review]\nagent="opencode"\nmodel="openai/fixture"\n')
        args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
        with service(home, False), session(args, home, port=host.server_port, opencode="fake") as (fd, _, data):
            headers[fd] = bytearray(data)
            completed(fd, data, lambda d: b"TestReview" in d)
            completed(fd, step(fd, b"\r"), lambda d: b"example.rs" in d)
            step(fd, b"c")
            paste(fd, b"Check indexing on empty input")
            step(fd, b"\x13")
            palette_action(fd, b"suggest a review skill")
            step(fd, b" ")
            step(fd, b"w")
            step(fd, b"\r")
            screen.update(bytes(headers.pop(fd)).split(b"\x1b[?1049h", 1)[1])
            step(fd, b"\x1b")
            step(fd, b"\x1b")
            os.write(fd, b"q")
        assert not host.writes and not (home / "requests").exists()
    return {"skill-sources": screen.image()}


def skill_apply(binary, mode=True):
    from installed import skill_flow
    screen = Screen()
    screen.update(skill_flow(binary.resolve(), capture=mode))
    return {"skill-apply": screen.image()}


def screenshots(binary, verify, scene=None):
    scene = scene or capture
    images = scene(binary)
    if verify:
        repeat = scene(binary)
        for name, image in images.items():
            if image.tobytes() != repeat[name].tobytes():
                raise RuntimeError(f"Unstable capture: {name}")
    return images


def save(images, folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, image in images.items():
        path = folder / f"{name}.png"
        image.save(path)
        print(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/rednib"))
    parser.add_argument("--before", type=Path, help="also capture this base revision binary")
    parser.add_argument("--out", type=Path, default=Path("target/screenshots"))
    parser.add_argument("--verify", action="store_true", help="require two pixel-identical runs")
    parser.add_argument("--light", action="store_true", help="show light-theme shortcuts and pointer")
    parser.add_argument("--gitlab", action="store_true", help="show a simulated GitLab project inbox")
    parser.add_argument("--gitlab-diff", action="store_true", help="open the simulated GitLab diff")
    parser.add_argument("--gitlab-threads", action="store_true", help="inspect simulated GitLab replies")
    parser.add_argument("--gitlab-submission", action="store_true", help="preview a simulated GitLab review")
    parser.add_argument("--gitlab-ready", action="store_true", help="select the explicit comment verdict")
    parser.add_argument("--gitlab-single", action="store_true", help="preview one selected GitLab note")
    parser.add_argument("--skill-sources", action="store_true", help="use --binary with the rednib test executable")
    parser.add_argument("--skill-apply", action="store_true", help="preview personal guidance with the rednib test executable")
    parser.add_argument("--skill-revision", action="store_true", help="preserve a separate personal rule")
    args = parser.parse_args()
    scene = gitlab if args.gitlab else capture
    if args.light:
        scene = light
    if args.gitlab_diff:
        scene = lambda binary: gitlab(binary, True)
    if args.gitlab_threads:
        scene = lambda binary: gitlab(binary, True, True)
    if args.gitlab_submission:
        scene = lambda binary: gitlab(binary, True, submission=True)
    if args.gitlab_ready:
        scene = lambda binary: gitlab(binary, True, submission="ready")
    if args.gitlab_single:
        scene = lambda binary: gitlab(binary, True, submission="single")
    if args.skill_sources:
        scene = skill_sources
    if args.skill_apply:
        scene = skill_apply
    if args.skill_revision:
        scene = lambda binary: skill_apply(binary, "revision")
    images = screenshots(args.binary, args.verify, scene)
    if args.before:
        before = screenshots(args.before, args.verify, scene)
        save(before, args.out / "before")
        save(images, args.out / "after")
        changed = [name for name in images if images[name].tobytes() != before[name].tobytes()]
        print("Changed screens:", ", ".join(changed) or "none")
    else:
        save(images, args.out)
