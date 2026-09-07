#!/usr/bin/env python3
"""Check Rust production-module dependencies against the planned workspace graph."""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path

# This is the module form of the Cargo dependency table approved for phase 7.
ALLOWED = {
    "domain": set(),
    "vision": {"domain"},
    "inspection": {"domain", "vision"},
    "application": {"domain", "inspection"},
    "adapters": {"domain", "application"},
    "authoring_adapters": {"domain", "application", "inspection", "vision"},
    "gui": {"domain", "application"},
    "bin": {"application", "adapters", "authoring_adapters", "inspection", "gui"},
    "tools": {"domain", "vision", "inspection", "application", "adapters", "gui", "bin"},
}

MODULE_GROUP = {
    "adapters": "adapters",
    "domain": "domain",
    "execution_contracts": "domain",
    "shape": "vision",
    "scheme": "inspection",
    "scheme_config": "inspection",
    "builtin_operators": "inspection",
    "inspection_plan": "inspection",
    "inspection": "inspection",
    "application": "application",
    "app_controller": "application",
    "camera": "application",
    "config": "application",
    "frame_store": "application",
    "runtime": "application",
    "gui": "gui",
    "lifecycle": "bin",
    "logging": "bin",
}

# Existing cycles are migration debt, not permission for new files to add the same
# dependency. Entries are production files observed at the WU1.1 baseline.
BASELINE_EXCEPTIONS: set[tuple[str, str]] = {
    (path, module)
    for path, module in (
        ("app_controller/actor.rs", "shape"),
        ("app_controller/actor/driver_responses.rs", "shape"),
        # WU5.1 migration-only crate-private Shape candidate payload.
        ("application/authoring.rs", "shape"),
        ("gui/color_extraction.rs", "scheme"),
        ("gui/color_extraction_view.rs", "scheme"),
        ("gui/edit.rs", "inspection"), ("gui/edit.rs", "scheme"),
        ("gui/edit_views.rs", "scheme"),
        ("gui/expression.rs", "scheme"),
        ("gui/expression_reference_view.rs", "scheme"),
        ("gui/form.rs", "scheme"),
        ("gui/operator_editor.rs", "scheme"),
        ("gui/reference_candidates.rs", "scheme"),
        ("gui/result_views.rs", "inspection"), ("gui/result_views.rs", "scheme"),
        ("gui/roi.rs", "inspection"), ("gui/roi.rs", "scheme"),
        ("gui/shape_authoring.rs", "scheme"),
        ("gui/shape_form.rs", "scheme"), ("gui/shape_form.rs", "shape"),
        ("gui/stage_selection.rs", "scheme"),
        ("gui/texts.rs", "scheme"),
        ("gui/update.rs", "scheme"), ("gui/update.rs", "shape"),
        ("gui/update/update_session.rs", "lifecycle"),
        ("gui.rs", "inspection"), ("gui.rs", "lifecycle"), ("gui.rs", "scheme"),
        ("lifecycle.rs", "domain"),
        ("scheme/manager.rs", "runtime"),
    )
}

TOKEN = re.compile(r"[A-Za-z_][A-Za-z0-9_]*|::|[{};,]")


def without_comments_and_literals(text: str) -> str:
    """Replace comments and literals while preserving newlines for diagnostics."""
    out = list(text)
    i = 0
    while i < len(text):
        if text.startswith("//", i):
            end = text.find("\n", i)
            end = len(text) if end < 0 else end
            out[i:end] = " " * (end - i)
            i = end
        elif text.startswith("/*", i):
            end = text.find("*/", i + 2)
            end = len(text) - 2 if end < 0 else end
            for j in range(i, end + 2):
                if out[j] != "\n":
                    out[j] = " "
            i = end + 2
        elif text[i] in {'"', "'"}:
            quote = text[i]
            # A lifetime is not a character literal.
            if quote == "'" and i + 1 < len(text) and text[i + 1].isalpha() and "'" not in text[i + 1 : i + 8]:
                i += 1
                continue
            j = i + 1
            while j < len(text):
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == quote:
                    j += 1
                    break
                j += 1
            for k in range(i, min(j, len(out))):
                if out[k] != "\n":
                    out[k] = " "
            i = j
        else:
            i += 1
    return "".join(out)


def referenced_modules(text: str) -> set[str]:
    tokens = TOKEN.findall(without_comments_and_literals(text))
    found: set[str] = set()
    for i in range(len(tokens) - 2):
        if tokens[i : i + 2] != ["crate", "::"]:
            continue
        if tokens[i + 2] != "{":
            found.add(tokens[i + 2])
            continue
        depth = 1
        j = i + 3
        expect_name = True
        while j < len(tokens) and depth:
            token = tokens[j]
            if token == "{":
                depth += 1
            elif token == "}":
                depth -= 1
            elif depth == 1 and expect_name and re.match(r"[A-Za-z_]", token):
                found.add(token)
                expect_name = False
            elif depth == 1 and token == ",":
                expect_name = True
            j += 1
    return found


def source_group(relative: Path) -> str | None:
    if relative.name in {"lib.rs", "main.rs"}:
        return "bin"
    top = relative.parts[0]
    if top == "camera" and relative.name == "nokhwa_adapter.rs":
        return "adapters"
    if top == "adapters" and relative.name == "authoring.rs":
        return "authoring_adapters"
    if top == "adapters" and relative.name == "presentation.rs":
        return "authoring_adapters"
    if top == "shape" and relative.name in {"qualification.rs", "qualification_runtime.rs"}:
        return "tools"
    return MODULE_GROUP.get(top if len(relative.parts) > 1 else relative.stem)


def production_files(src: Path):
    for path in sorted(src.rglob("*.rs")):
        relative = path.relative_to(src)
        if any(part.endswith("_tests") or part in {"gui_tests", "tests"} for part in relative.parts):
            continue
        if relative.name.endswith("_tests.rs") or relative.name == "tests.rs":
            continue
        yield path, relative


def check(root: Path) -> list[str]:
    src = root / "src"
    errors: list[str] = []
    if not src.is_dir():
        return [f"source directory does not exist: {src}"]
    for path, relative in production_files(src):
        owner = source_group(relative)
        if owner is None:
            top = relative.parts[0] if len(relative.parts) > 1 else relative.stem
            errors.append(
                f"{relative}: unknown production module '{top}'; add it to MODULE_GROUP"
            )
            continue
        source_module = relative.parts[0] if len(relative.parts) > 1 else relative.stem
        for module in sorted(referenced_modules(path.read_text(encoding="utf-8"))):
            # These are distinct logical boundaries even though both map to the
            # phase-7 domain crate group. Do not let same-group mapping hide a
            # reverse dependency from domain into execution contracts.
            if source_module == "domain" and module == "execution_contracts":
                errors.append(
                    f"{relative}: domain must not depend on execution_contracts "
                    "(crate::execution_contracts)"
                )
                continue
            if source_module == "execution_contracts" and module in {
                "scheme",
                "shape",
                "inspection",
                "app_controller",
                "camera",
                "config",
                "frame_store",
                "gui",
                "lifecycle",
                "logging",
                "runtime",
            }:
                errors.append(
                    f"{relative}: execution_contracts must not depend on {module} "
                    f"(crate::{module})"
                )
                continue
            if source_module == "inspection" and module in {
                "scheme_config",
                "builtin_operators",
                "shape",
                "config",
            }:
                errors.append(
                    f"{relative}: inspection runtime must not depend on {module} "
                    f"(crate::{module})"
                )
                continue
            if relative.as_posix() == "app_controller/snapshot.rs" and module in {
                "builtin_operators",
                "shape",
            }:
                errors.append(
                    f"{relative}: snapshot must use the application presentation registry "
                    f"instead of crate::{module}"
                )
                continue
            target = MODULE_GROUP.get(module)
            if target is None or target == owner or target in ALLOWED[owner]:
                continue
            key = (relative.as_posix(), module)
            if key not in BASELINE_EXCEPTIONS:
                errors.append(f"{relative}: {owner} must not depend on {target} (crate::{module})")
    return errors


def self_test() -> list[str]:
    """Exercise positive and negative checks in isolated temporary repositories."""
    cases = {
        "allowed dependency": ({"gui.rs": "use crate::domain::Frame;\n"}, False),
        "forbidden dependency": ({"domain.rs": "use crate::gui::View;\n"}, True),
        "domain cannot depend on execution contracts": (
            {"domain.rs": "use crate::execution_contracts::FiniteF64;\n"},
            True,
        ),
        "execution contracts cannot depend on runtime": (
            {"execution_contracts.rs": "use crate::inspection::result::InspectionError;\n"},
            True,
        ),
        "execution contracts cannot depend on shape": (
            {"execution_contracts.rs": "use crate::shape::Matcher;\n"},
            True,
        ),
        "inspection runtime cannot depend on config domain": (
            {"inspection.rs": "use crate::scheme_config::ExpressionValue;\n"},
            True,
        ),
        "snapshot cannot depend on builtin projectors": (
            {"app_controller/snapshot.rs": "use crate::builtin_operators::color_mean_match;\n"},
            True,
        ),
        "unknown top-level module": ({"unclassified.rs": "pub struct Value;\n"}, True),
        "comments and strings ignored": (
            {"domain.rs": '// crate::gui::View\nconst TEXT: &str = "crate::gui::View";\n'},
            False,
        ),
    }
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="check-architecture-") as directory:
        base = Path(directory)
        for index, (name, (files, should_fail)) in enumerate(cases.items()):
            root = base / str(index)
            src = root / "src"
            src.mkdir(parents=True)
            for relative, contents in files.items():
                destination = src / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_text(contents, encoding="utf-8")
            errors = check(root)
            if bool(errors) != should_fail:
                outcome = "failed" if errors else "passed"
                failures.append(f"{name}: unexpectedly {outcome}: {errors}")
    return failures


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    errors = self_test() if args.self_test else check(args.root.resolve())
    if errors:
        label = "self-test" if args.self_test else "architecture dependency check"
        print(f"{label} failed:", file=sys.stderr)
        for error in errors:
            print(f"  {error}", file=sys.stderr)
        return 1
    if args.self_test:
        print("architecture dependency self-test passed")
    else:
        print("architecture dependency check passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
