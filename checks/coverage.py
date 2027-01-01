"""Check changed Rust lines using only the workspace's regular unit tests."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs)


def llvm(tool):
    host = re.search(r"^host: (.+)$", output("rustc", "-vV"), re.M)[1]
    bundled = Path(output("rustc", "--print", "sysroot").strip()) / "lib/rustlib" / host / "bin" / tool
    return bundled if bundled.is_file() else shutil.which(tool) or tool


def changed(base):
    diff = output("git", "diff", "--no-color", "--no-ext-diff", "-U0", base, "--", "crates/**/*.rs")
    files = {}
    for line in diff.splitlines():
        if line.startswith("+++ b/"):
            path = Path(line[6:])
            files[path] = set()
        elif match := re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", line):
            start = int(match[1])
            files[path].update(range(start, start + int(match[2] or 1)))
    return files


def ignored_tests(source):
    # Only skip explicitly ignored, rustfmt-formatted test functions.
    indent = None
    for number, line in enumerate(source, 1):
        if match := re.fullmatch(r"(\s*)#\[ignore(?: = .*)?\]", line):
            if not source[number].startswith(match[1] + "fn "):
                continue
            indent = match[1]
        elif indent is not None:
            yield number
            if line == indent + "}":
                indent = None


def measure(folder):
    env = dict(os.environ, CARGO_TARGET_DIR="target/coverage", CARGO_PROFILE_TEST_DEBUG="0",
               RUSTFLAGS="-C instrument-coverage", LLVM_PROFILE_FILE=os.devnull)
    build = output("cargo", "test", "--workspace", "--locked", "--lib", "--bins",
                   "--no-run", "--message-format=json-render-diagnostics", env=env)
    counts = {}
    for artifact in map(json.loads, build.splitlines()):
        if artifact.get("executable") and artifact["profile"]["test"]:
            binary = artifact["executable"]
            run = folder / Path(binary).name
            run.mkdir()
            subprocess.run([binary, "--quiet"], cwd=Path(artifact["manifest_path"]).parent,
                           env=dict(os.environ, LLVM_PROFILE_FILE=str(run / "%m-%p.profraw")),
                           check=True)
            # Shared dependencies can have different coverage maps in each
            # harness. Combine line counts only after exporting each profile.
            collect(binary, run, counts)
    if not counts:
        sys.exit("No workspace coverage data")
    return counts


def collect(binary, folder, counts):
    profile = folder / "unit.profdata"
    subprocess.run([llvm("llvm-profdata"), "merge", "-sparse", *folder.glob("*.profraw"),
                    "-o", profile], check=True)
    lcov = output(llvm("llvm-cov"), "export", binary, "-format=lcov", "-skip-functions",
                  f"-instr-profile={profile}", "crates")
    for line in lcov.splitlines():
        if line.startswith("SF:"):
            path = Path(line[3:]).resolve().relative_to(Path.cwd())
            counts.setdefault(path, {})
        elif line.startswith("DA:"):
            number, hits = line[3:].split(",")[:2]
            counts[path][int(number)] = counts[path].get(int(number), 0) + int(hits)


def report(changes, counts):
    total = missed = 0
    for path, lines in changes.items():
        source = path.read_text().splitlines()
        if lines and path not in counts:
            print(f"{path}: no line data for this file (check platform and build configuration)")
        mapped = lines & counts.get(path, {}).keys()
        ignored = mapped.intersection(ignored_tests(source))
        tested = mapped - ignored
        gaps = sorted(n for n in tested if not counts[path][n])
        total += len(tested)
        missed += len(gaps)
        print(f"{path}: {len(tested)-len(gaps)}/{len(tested)} changed lines, {len(ignored)} ignored fixture lines")
        for n in gaps:
            print(f"  {n}: {source[n-1].strip()}")
    print(f"Unit tests covered {total-missed}/{total} changed executable Rust lines")
    return int(bool(missed))


if __name__ == "__main__":
    changes = changed(sys.argv[1])
    with tempfile.TemporaryDirectory() as folder:
        sys.exit(report(changes, measure(Path(folder))))
