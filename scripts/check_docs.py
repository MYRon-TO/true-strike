#!/usr/bin/env python3
"""Check maintained documentation links and registered command names."""

from __future__ import annotations

import argparse
import json
import re
import shlex
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote

MAINTAINED = (
    "README.md",
    "docs/README.md",
    "docs/core",
    "docs/acceptance",
    "docs/qualification",
    "docs/workspace.md",
)
LINK_RE = re.compile(r"(?<!!)\[[^\]]*\]\(([^)]+)\)|!\[[^\]]*\]\(([^)]+)\)")
FENCE_RE = re.compile(r"^```(?:bash|sh|console)\s*$")
REGISTERED_COMMANDS = {
    "cargo", "python3", "git", "nix", "env", "ls", "stat", "id", "getfacl",
    "v4l2-ctl", "for", "done",
}
CARGO_SUBCOMMANDS = {"build", "check", "clippy", "fmt", "metadata", "run", "test", "tree"}


def maintained_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for item in MAINTAINED:
        path = root / item
        if path.is_file():
            files.append(path)
        elif path.is_dir():
            files.extend(sorted(path.rglob("*.md")))
        else:
            raise ValueError(f"maintained documentation path is missing: {item}")
    return sorted(set(files))


def cargo_metadata(root: Path, metadata_json: Path | None) -> dict:
    if metadata_json is not None:
        return json.loads(metadata_json.read_text(encoding="utf-8"))
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=root,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    )
    return json.loads(result.stdout)


def check_links(root: Path, files: list[Path]) -> list[str]:
    errors: list[str] = []
    for path in files:
        text = path.read_text(encoding="utf-8")
        for match in LINK_RE.finditer(text):
            raw = (match.group(1) or match.group(2)).strip()
            destination = raw.split(maxsplit=1)[0].strip("<>")
            if not destination or destination.startswith(("#", "/")) or "://" in destination or destination.startswith("mailto:"):
                continue
            relative = unquote(destination.split("#", 1)[0].split("?", 1)[0])
            target = path.parent / relative
            if not target.exists():
                errors.append(f"{path.relative_to(root)}: broken relative link: {destination}")
    return errors


def command_lines(text: str):
    in_fence = False
    for line_number, line in enumerate(text.splitlines(), 1):
        if not in_fence and FENCE_RE.match(line):
            in_fence = True
            continue
        if in_fence and line.startswith("```"):
            in_fence = False
            continue
        if not in_fence:
            continue
        stripped = line.strip()
        if not stripped or stripped.startswith("#") or stripped in {"do", "done"}:
            continue
        yield line_number, stripped


def command_tokens(line: str) -> list[str]:
    tokens = shlex.split(line, comments=True)
    if not tokens:
        return []
    while tokens and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", tokens[0]):
        tokens.pop(0)
    if tokens and tokens[0] == "env":
        tokens.pop(0)
        while tokens:
            if tokens[0] in {"-u", "--unset"} and len(tokens) > 1:
                del tokens[:2]
            elif tokens[0].startswith("-") or "=" in tokens[0]:
                tokens.pop(0)
            else:
                break
    if tokens and tokens[0] == "nix" and "--command" in tokens:
        tokens = tokens[tokens.index("--command") + 1 :]
    return tokens


def package_catalog(metadata: dict) -> dict[str, dict]:
    return {package["name"]: package for package in metadata.get("packages", [])}


def option_values(tokens: list[str], short: str, long: str) -> list[str]:
    values: list[str] = []
    for index, token in enumerate(tokens):
        if token in {short, long} and index + 1 < len(tokens):
            values.append(tokens[index + 1])
        elif token.startswith(long + "="):
            values.append(token.split("=", 1)[1])
    return values


def check_commands(root: Path, files: list[Path], metadata: dict) -> list[str]:
    errors: list[str] = []
    packages = package_catalog(metadata)
    for path in files:
        for line_number, line in command_lines(path.read_text(encoding="utf-8")):
            location = f"{path.relative_to(root)}:{line_number}"
            try:
                tokens = command_tokens(line)
            except ValueError as error:
                errors.append(f"{location}: malformed shell command: {error}")
                continue
            if not tokens or tokens[0] in {"do", "then"}:
                continue
            command = tokens[0]
            if command not in REGISTERED_COMMANDS:
                errors.append(f"{location}: unregistered command: {command}")
                continue
            if command == "python3" and len(tokens) > 1 and tokens[1].endswith(".py"):
                if not (root / tokens[1]).is_file():
                    errors.append(f"{location}: unknown Python script: {tokens[1]}")
            if command != "cargo":
                continue
            if len(tokens) < 2 or tokens[1] not in CARGO_SUBCOMMANDS:
                subcommand = tokens[1] if len(tokens) > 1 else "<missing>"
                errors.append(f"{location}: unsupported Cargo subcommand: {subcommand}")
                continue
            selected = option_values(tokens, "-p", "--package")
            for package_name in selected:
                if package_name not in packages:
                    errors.append(f"{location}: unknown Cargo package: {package_name}")
            if len(selected) != 1:
                continue
            package = packages.get(selected[0])
            if package is None:
                continue
            feature_names = set(package.get("features", {}))
            for value in option_values(tokens, "-F", "--features"):
                for feature in value.split(","):
                    if feature and feature not in feature_names:
                        errors.append(f"{location}: unknown feature {feature!r} for package {selected[0]}")
            targets = package.get("targets", [])
            for kind, option in (("bin", "--bin"), ("test", "--test")):
                names = option_values(tokens, option, option)
                available = {target["name"] for target in targets if kind in target.get("kind", [])}
                for name in names:
                    if name not in available:
                        errors.append(f"{location}: unknown {kind} target {name!r} for package {selected[0]}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, help="repository root (defaults to script parent)")
    parser.add_argument("--metadata-json", type=Path, help="use saved cargo metadata (fixture support)")
    args = parser.parse_args()
    root = (args.root or Path(__file__).resolve().parents[1]).resolve()
    try:
        files = maintained_files(root)
        metadata = cargo_metadata(root, args.metadata_json)
        errors = check_links(root, files) + check_commands(root, files, metadata)
    except (OSError, ValueError, subprocess.CalledProcessError, json.JSONDecodeError) as error:
        print(f"documentation check failed: {error}", file=sys.stderr)
        return 1
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"documentation check passed: {len(files)} maintained files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
