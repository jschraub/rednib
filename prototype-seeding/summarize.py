"""Print median results from a completed measure.py JSON Lines file."""
import json
from statistics import median
import sys


def table(rows, kind):
    methods = sorted({row[kind]["method"] for row in rows if kind in row})
    file_probe = kind == "cache" and any("file_ms" in row.get(kind, {}) for row in rows)
    if kind == "cache":
        columns = ["Seed ms", "Verify ms", "Repack ms", "Pack KiB", "Extra KiB",
                   "Hydrate ms", "Initial exclusive KiB", "Repacked exclusive KiB"]
        if file_probe:
            columns.extend(["File ms", "File KiB", "Seed + file ms"])
    else:
        columns = ["First ms", "Flush ms", "Next two ms", "3 probes ms",
                   "Initial unique KiB", "Edited unique KiB"]
    print("| Method |", " | ".join(columns), "|")
    print("| --- |" + " ---: |" * len(columns))
    for method in methods:
        group = [r[kind] for r in rows if kind in r and r[kind]["method"] == method]

        def value(key, scale=1):
            if key not in group[0]:
                return "–"
            return f"{median(r[key] for r in group) / scale:.2f}"

        def space(key):
            if key not in group[0] or "exclusive" not in group[0][key]:
                return "–"
            # All sharing between worktrees is contained within this set.
            return str(median(r[key]["exclusive"] + (r[key]["set_shared"]
                              if kind == "worktrees" else 0) for r in group) / 1024)

        if kind == "cache":
            cells = [value("seed_ms"), value("verify_ms"), value("repack_ms"),
                     value("pack_received", 1024), value("additional_pack_received", 1024),
                     value("hydrate_ms"), space("initial"), space("repacked")]
            if file_probe:
                total = median(r["seed_ms"] + r["file_ms"] for r in group)
                cells.extend([value("file_ms"), value("file_pack", 1024), f"{total:.2f}"])
        else:
            cells = [value("first_ms"), value("flush_ms"), value("extra_ms"),
                     value("readers_ms"), space("initial"), space("edited")]
        print("|", method, "|", " | ".join(cells), "|")
    print()


records = [json.loads(line) for line in sys.stdin]
for shape in sorted({r["shape"] for r in records if "shape" in r}):
    rows = [r for r in records if r.get("shape") == shape]
    if rows[-1].get("checks") != "passed":
        raise SystemExit(f"Incomplete run: {shape}")
    print(f"### {shape.capitalize()}\n")
    table(rows, "cache")
    table(rows, "worktrees")
