#!/usr/bin/env python3
"""Enforce the Rust source-size limits without spawning a process per file."""

import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def source_limit(name, default):
    value = os.environ.get(name) or str(default)
    if not re.fullmatch(r"[1-9][0-9]*", value):
        raise ValueError(f"Rust source-size limits must be positive integers (got '{value}').")
    return int(value)


def is_test_source(path):
    return (any(folder in path for folder in ("/tests/", "/benches/", "/benchmarks/"))
            or path.endswith(("/tests.rs", "_tests.rs")))


def main():
    try:
        production_limit = source_limit("GITCOMET_MAX_PRODUCTION_RS_LINES", 3500)
        test_limit = source_limit("GITCOMET_MAX_TEST_RS_LINES", 5500)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 2
    # Include untracked development files, exclude build output, skip deletions.
    listed = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "crates/**/*.rs"],
        cwd=ROOT,
    )
    failed = False
    checked = 0
    for raw in listed.split(b"\0"):
        if not raw:
            continue
        name = os.fsdecode(raw)
        path = ROOT / name
        if not path.is_file():
            continue
        checked += 1
        test_source = is_test_source(name)
        kind, limit = ("test/benchmark", test_limit) if test_source else ("production", production_limit)
        # Count LF bytes like wc -l; decoding and platform newline conversion
        # must not change the count (inline tests still count as production).
        with path.open("rb") as source:
            lines = sum(chunk.count(b"\n") for chunk in iter(lambda: source.read(1024 * 1024), b""))
        if lines > limit:
            print(f"{name} has {lines} lines; {kind} Rust files are limited to {limit}.", file=sys.stderr)
            failed = True
    if failed:
        print("Split the reported file into cohesive modules before adding more code.", file=sys.stderr)
        return 1
    print(f"Rust source layout check passed for {checked} files "
          f"(production <= {production_limit}, tests/benches <= {test_limit} lines).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
