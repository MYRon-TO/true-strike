#!/usr/bin/env python3
"""Verify that acceptance-index entries name tests actually exposed by Cargo."""

from __future__ import annotations

import argparse
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import Iterable

HEADER = ["target", "test_name", "specification"]
WORKSPACE_ROOT = Path(__file__).resolve().parents[1]


class VerificationError(Exception):
    pass


def read_index(path: Path) -> list[tuple[str, str, str]]:
    try:
        with path.open(encoding="utf-8", newline="") as source:
            rows = list(csv.reader(source, delimiter="\t"))
    except OSError as error:
        raise VerificationError(f"cannot read index {path}: {error}") from error
    if not rows or rows[0] != HEADER:
        raise VerificationError(f"index header must be: {' | '.join(HEADER)}")

    entries: list[tuple[str, str, str]] = []
    seen: set[tuple[str, str]] = set()
    for line_number, row in enumerate(rows[1:], 2):
        if len(row) != 3 or any(not value.strip() for value in row):
            raise VerificationError(f"line {line_number}: all three columns are required")
        target, test_name, specification = (value.strip() for value in row)
        key = (target, test_name)
        if key in seen:
            raise VerificationError(
                f"line {line_number}: duplicate acceptance item {target}:{test_name}"
            )
        seen.add(key)
        entries.append((target, test_name, specification))
    if not entries:
        raise VerificationError("index contains zero acceptance items")
    return entries


def cargo_tests(target: str, cargo: str = "cargo", cwd: Path | None = None) -> set[str]:
    command = [cargo, "test"]
    package: str | None = None
    cargo_target = target
    if "/" in target:
        package, cargo_target = target.split("/", 1)
        if not package or not cargo_target:
            raise VerificationError(f"invalid package-qualified target {target!r}")
        command.extend(["-p", package])
        if package == "true-strike-bin" and cargo_target != "lib":
            command.extend(["--features", "test-support"])
    if cargo_target == "lib":
        command.append("--lib")
    else:
        command.extend(["--test", cargo_target])
    command.extend(["--", "--list"])
    result = subprocess.run(command, cwd=cwd, text=True, capture_output=True, check=False)
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip().splitlines()
        suffix = f": {detail[-1]}" if detail else ""
        raise VerificationError(f"unknown or unavailable target {target!r}{suffix}")

    tests = {
        line[: -len(": test")]
        for line in result.stdout.splitlines()
        if line.endswith(": test")
    }
    if not tests:
        raise VerificationError(f"target {target!r} lists zero tests")
    return tests


def verify(path: Path, cargo: str = "cargo", cwd: Path | None = None) -> int:
    entries = read_index(path)
    by_target: dict[str, list[str]] = {}
    for target, test_name, _ in entries:
        by_target.setdefault(target, []).append(test_name)

    matched = 0
    for target, expected_names in by_target.items():
        actual_names = cargo_tests(target, cargo=cargo, cwd=cwd)
        for test_name in expected_names:
            if test_name not in actual_names:
                raise VerificationError(
                    f"test {test_name!r} does not exist in target {target!r}"
                )
            matched += 1
    if matched == 0:
        raise VerificationError("acceptance index matched zero tests")
    return matched


def write_index(path: Path, rows: Iterable[tuple[str, str, str]]) -> None:
    with path.open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t", lineterminator="\n")
        writer.writerow(HEADER)
        writer.writerows(rows)


def self_test() -> None:
    with tempfile.TemporaryDirectory(prefix="acceptance-index-") as directory:
        root = Path(directory)
        fake_cargo = root / "cargo"
        fake_cargo.write_text(
            """#!/usr/bin/env python3
import sys
if '--lib' in sys.argv:
    print('library::works: test')
elif '--test' in sys.argv:
    target = sys.argv[sys.argv.index('--test') + 1]
    if target == 'alpha':
        print('suite::exists: test')
    elif target == 'empty':
        print('0 tests, 0 benchmarks')
    else:
        print('unknown test target', file=sys.stderr)
        raise SystemExit(101)
""",
            encoding="utf-8",
        )
        fake_cargo.chmod(0o755)
        manifest = root / "index.tsv"

        cases = [
            ("nonexistent test", [("alpha", "suite::missing", "REQ")]),
            ("renamed test", [("alpha", "suite::old_name", "REQ")]),
            (
                "duplicate item",
                [("alpha", "suite::exists", "REQ"), ("alpha", "suite::exists", "REQ")],
            ),
            ("target with zero tests", [("empty", "suite::exists", "REQ")]),
            ("unknown target", [("missing", "suite::exists", "REQ")]),
            ("invalid package-qualified target", [("/alpha", "suite::exists", "REQ")]),
            ("zero matching items", []),
        ]
        for label, rows in cases:
            write_index(manifest, rows)
            try:
                verify(manifest, cargo=str(fake_cargo), cwd=root)
            except VerificationError:
                continue
            raise VerificationError(f"self-test failed: {label} was accepted")

        write_index(manifest, [("alpha", "suite::exists", "REQ")])
        if verify(manifest, cargo=str(fake_cargo), cwd=root) != 1:
            raise VerificationError("self-test failed: valid index did not match once")

        write_index(
            manifest,
            [("true-strike-inspection/alpha", "suite::exists", "REQ")],
        )
        if verify(manifest, cargo=str(fake_cargo), cwd=root) != 1:
            raise VerificationError(
                "self-test failed: package-qualified target did not match once"
            )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("index", nargs="?", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    try:
        if args.self_test:
            if args.index is not None:
                parser.error("an index path cannot be combined with --self-test")
            self_test()
            print("acceptance index self-test passed")
        else:
            if args.index is None:
                parser.error("an index path is required")
            count = verify(
                args.index,
                cargo=os.environ.get("CARGO", "cargo"),
                cwd=WORKSPACE_ROOT,
            )
            print(f"acceptance index verified: {count} entries")
    except VerificationError as error:
        print(f"acceptance index verification failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
