#!/usr/bin/env python3
"""Check Rust production-module dependencies against the planned workspace graph."""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
import tomllib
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
    "bin": {"domain", "application", "adapters", "authoring_adapters", "inspection", "gui"},
    "tools": {"domain", "vision", "inspection", "application", "adapters", "gui", "bin"},
}

WORKSPACE_PACKAGES = {
    "true-strike-domain",
    "true-strike-vision",
    "true-strike-inspection",
    "true-strike-application",
    "true-strike-adapters",
    "true-strike-gui",
    "true-strike-bin",
    "true-strike-tools",
}
PRODUCTION_PACKAGES = WORKSPACE_PACKAGES - {"true-strike-tools"}

DEPENDENCY_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")
QUALIFICATION_FEATURES = {"qualification-support"}


def dependency_tables(manifest: dict):
    """Yield every Cargo dependency table, including target-specific tables."""
    for table_name in DEPENDENCY_TABLES:
        yield table_name, manifest.get(table_name, {})
    for target_name, target in manifest.get("target", {}).items():
        if not isinstance(target, dict):
            continue
        for table_name in DEPENDENCY_TABLES:
            yield f"target.{target_name}.{table_name}", target.get(table_name, {})


def merged_dependency_specification(
    dependency: str, specification: object, workspace_dependencies: dict
) -> tuple[str, set[str]]:
    """Resolve package rename/workspace inheritance and collect enabled features."""
    local = specification if isinstance(specification, dict) else {}
    inherited = (
        workspace_dependencies.get(dependency, {})
        if isinstance(local, dict) and local.get("workspace") is True
        else {}
    )
    inherited = inherited if isinstance(inherited, dict) else {}
    package = local.get("package", inherited.get("package", dependency))
    features = set(inherited.get("features", [])) | set(local.get("features", []))
    return package, features


def production_manifest_policy_errors(
    member: str, manifest: dict, workspace_dependencies: dict
) -> list[str]:
    errors = []
    dependency_aliases: dict[str, str] = {}
    for table_name, dependencies in dependency_tables(manifest):
        if not isinstance(dependencies, dict):
            continue
        for dependency, specification in dependencies.items():
            package, features = merged_dependency_specification(
                dependency, specification, workspace_dependencies
            )
            dependency_aliases[dependency] = package
            if package == "true-strike-tools":
                errors.append(
                    f"{member}/Cargo.toml: production {table_name} must not depend on true-strike-tools (dependency {dependency})"
                )
            forbidden = features & QUALIFICATION_FEATURES
            if forbidden:
                errors.append(
                    f"{member}/Cargo.toml: production {table_name} dependency {dependency} must not enable {sorted(forbidden)}"
                )

    # Defining diagnostics is valid; activating it locally or forwarding it is not.
    for feature, values in manifest.get("features", {}).items():
        if not isinstance(values, list):
            continue
        for value in values:
            if not isinstance(value, str):
                continue
            if value in QUALIFICATION_FEATURES:
                errors.append(
                    f"{member}/Cargo.toml: production feature {feature} must not activate {value}"
                )
            if "/" not in value:
                continue
            dependency, forwarded = value.split("/", 1)
            dependency = dependency.removeprefix("dep:").removesuffix("?")
            forwarded = forwarded.removeprefix("dep:")
            if forwarded in QUALIFICATION_FEATURES:
                package = dependency_aliases.get(dependency, dependency)
                errors.append(
                    f"{member}/Cargo.toml: production feature {feature} must not forward {forwarded} to {package}"
                )
    return errors


def workspace_manifest_errors(root: Path) -> list[str]:
    manifest_path = root / "Cargo.toml"
    if not manifest_path.is_file():
        return []
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    errors = []
    if "package" in manifest:
        errors.append("Cargo.toml: workspace root must be virtual")
    members = manifest.get("workspace", {}).get("members", [])
    names = set()
    for member in members:
        package_manifest = root / member / "Cargo.toml"
        try:
            package = tomllib.loads(package_manifest.read_text(encoding="utf-8"))["package"]
            names.add(package["name"])
        except (OSError, KeyError, tomllib.TOMLDecodeError) as error:
            errors.append(f"{member}/Cargo.toml: invalid workspace package: {error}")
    if names != WORKSPACE_PACKAGES or len(members) != 8:
        errors.append(f"Cargo.toml: workspace must contain exactly the approved 8 packages, got {sorted(names)}")
    workspace_dependencies = manifest.get("workspace", {}).get("dependencies", {})
    for member in members:
        package_manifest = root / member / "Cargo.toml"
        if not package_manifest.is_file():
            continue
        parsed = tomllib.loads(package_manifest.read_text(encoding="utf-8"))
        package = parsed.get("package", {})
        if package.get("name") not in PRODUCTION_PACKAGES:
            continue
        errors.extend(
            production_manifest_policy_errors(member, parsed, workspace_dependencies)
        )
    return errors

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
    "bootstrap": "bin",
    "logging": "bin",
    "lifecycle": "bin",
}

# Existing cycles are migration debt, not permission for new files to add the same
# dependency. Entries are production files observed at the WU1.1 baseline.
BASELINE_EXCEPTIONS: set[tuple[str, str]] = {
    (path, module)
    for path, module in (
        # WU5.1 migration-only crate-private Shape candidate payload.
        ("application/authoring.rs", "shape"),
        ("gui/edit.rs", "inspection"), ("gui/edit.rs", "scheme"),
        ("gui/edit_views.rs", "scheme"),
        ("gui/expression.rs", "scheme"),
        ("gui/expression_reference_view.rs", "scheme"),
        ("gui/reference_candidates.rs", "scheme"),
        ("gui/result_views.rs", "inspection"),
        ("gui/roi.rs", "inspection"),
        ("gui/texts.rs", "scheme"),
        ("gui.rs", "inspection"), ("gui.rs", "scheme"),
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
            if quote == "'" and i + 1 < len(text) and (text[i + 1].isalpha() or text[i + 1] == "_"):
                # Rust lifetimes are an apostrophe followed by an identifier and
                # no closing apostrophe immediately after that identifier.
                lifetime_end = i + 2
                while lifetime_end < len(text) and (
                    text[lifetime_end].isalnum() or text[lifetime_end] == "_"
                ):
                    lifetime_end += 1
                if lifetime_end >= len(text) or text[lifetime_end] != "'":
                    i = lifetime_end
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


def operator_id_literals(text: str):
    """Yield exact built-in operator ID string literals outside comments."""
    ids = {"color_mean_match", "shape_template_match"}
    i = 0
    while i < len(text):
        if text.startswith("//", i):
            end = text.find("\n", i)
            i = len(text) if end < 0 else end
            continue
        if text.startswith("/*", i):
            end = text.find("*/", i + 2)
            i = len(text) if end < 0 else end + 2
            continue

        raw = re.match(r"(?:br|r)(?P<hashes>#{0,255})\"", text[i:])
        if raw:
            hashes = raw.group("hashes")
            content_start = i + raw.end()
            terminator = '"' + hashes
            end = text.find(terminator, content_start)
            if end < 0:
                return
            value = text[content_start:end]
            if value in ids:
                yield i, value
            i = end + len(terminator)
            continue

        if text[i] == '"':
            start = i
            i += 1
            value = []
            escaped = False
            while i < len(text):
                if text[i] == "\\":
                    escaped = True
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                value.append(text[i])
                i += 1
            if not escaped and "".join(value) in ids:
                yield start, "".join(value)
            continue

        if text[i] == "'":
            # Skip character literals, but leave lifetime-like apostrophes alone.
            char_end = i + 1
            if char_end < len(text) and text[char_end] == "\\":
                char_end += 2
            else:
                char_end += 1
            if char_end < len(text) and text[char_end] == "'":
                i = char_end + 1
                continue
        i += 1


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


INSPECTION_FACADE_MODULES = {
    "config": "scheme_config",
    "descriptor": "builtin_operators",
    "operators": "builtin_operators",
    "plan": "inspection_plan",
    "runtime": "inspection",
}


def referenced_inspection_modules(text: str) -> set[str]:
    """Resolve local and formal-facade spellings used inside the inspection crate."""
    found = {
        INSPECTION_FACADE_MODULES.get(module, module)
        for module in referenced_modules(text)
    }
    clean = without_comments_and_literals(text)
    crate_names = {"true_strike_inspection"}
    crate_names.update(
        re.findall(
            r"\buse\s+true_strike_inspection\s+as\s+([A-Za-z_]\w*)\s*;",
            clean,
        )
    )
    crate_path = "|".join(re.escape(name) for name in sorted(crate_names))
    for match in re.finditer(
        rf"\b(?:{crate_path})\s*::\s*(?:\{{\s*)?([A-Za-z_]\w*)", clean
    ):
        module = match.group(1)
        found.add(INSPECTION_FACADE_MODULES.get(module, module))
    return found


def source_group(relative: Path) -> str | None:
    if relative.name in {"lib.rs", "main.rs"}:
        return "bin"
    top = relative.parts[0]
    if relative.name in {"nokhwa_adapter.rs", "v4l_camera.rs"}:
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

def production_source(text: str) -> str:
    """Remove cfg(test) items while retaining production literals for boundary checks."""
    clean = without_comments_and_literals(text)
    result = list(text)
    test_cfg = r'#\s*\[\s*cfg\s*\(\s*(?:test|any\s*\(\s*test\s*,\s*feature\s*=\s*"test-support"\s*\))\s*\)\s*\]'
    for match in re.finditer(test_cfg, text):
        start = match.start()
        cursor = match.end()
        paren_depth = 0
        bracket_depth = 0
        angle_depth = 0
        while cursor < len(clean):
            character = clean[cursor]
            if character == "(":
                paren_depth += 1
            elif character == ")":
                paren_depth -= 1
            elif character == "[":
                bracket_depth += 1
            elif character == "]":
                bracket_depth -= 1
            elif character == "<":
                angle_depth += 1
            elif character == ">" and angle_depth:
                angle_depth -= 1
            elif paren_depth == 0 and bracket_depth == 0 and angle_depth == 0:
                if character == "{":
                    depth = 1
                    cursor += 1
                    while cursor < len(clean) and depth:
                        if clean[cursor] == "{":
                            depth += 1
                        elif clean[cursor] == "}":
                            depth -= 1
                        cursor += 1
                    break
                if character in ";,":
                    cursor += 1
                    break
            cursor += 1
        for index in range(start, cursor):
            if result[index] != "\n":
                result[index] = " "
    return "".join(result)


def gui_boundary_errors(relative: Path, source: str) -> list[str]:
    errors = []
    clean = without_comments_and_literals(source)
    clean = re.sub(r"\bOperatorAuthoringCapability\s*::\s*ShapeTemplate\b", "AUTHORING_CAPABILITY", clean)
    for forbidden in (r"\bDraftMutation\b", r"\bParameterValue\b", r"\bShapeTemplate\b", r"\bColorMeasurementError\b", r"\bAuthoringError\b", r"\bfrom_operator_id\b", r"\boperators\b", r"\bcrate::builtin_operators\b", r"\bcrate::shape\b"):
        if re.search(forbidden, clean):
            errors.append(f"{relative}: GUI must consume application DTOs ({forbidden})")
    return errors


GUI_CAMERA_READ_CONTRACTS = {
    "CameraDeviceSummary",
    "CameraEnumerationError",
    "CameraOpenError",
}


def gui_camera_boundary_errors(relative: Path, source: str) -> list[str]:
    """Reject GUI access to camera implementations while retaining read-only DTOs."""
    clean = without_comments_and_literals(source)
    compact = re.sub(r"\s*::\s*", "::", clean)
    if not re.search(r"\bcrate::(?:\{\s*)?camera\b", compact):
        return []

    errors = []
    forbidden_implementations = {"actor", "fake", "message", "nokhwa_adapter", "NokhwaCameraFactory"}
    for module in sorted(forbidden_implementations):
        if re.search(rf"\bcamera::(?:\{{[^;]*\b)?{module}\b", compact):
            errors.append(f"{relative}: GUI must not depend on camera implementation '{module}'")

    adapter_prefix = r"\bcamera::(?:\{\s*)?adapter"
    if not re.search(adapter_prefix, compact):
        return errors

    referenced_contracts = set(
        re.findall(adapter_prefix + r"::\s*([A-Za-z_]\w*)", compact)
    )
    for group in re.findall(adapter_prefix + r"::\s*\{([^}]*)\}", compact):
        for item in group.split(","):
            name = re.match(r"\s*([A-Za-z_]\w*)", item)
            if name:
                referenced_contracts.add(name.group(1))
    for name in sorted(referenced_contracts - GUI_CAMERA_READ_CONTRACTS):
        errors.append(f"{relative}: GUI must not depend on camera adapter capability '{name}'")
    if re.search(r"\badapter\s+as\s+\w+\s*[;,}]", clean) or re.search(
        r"\badapter\s*[;,}]", clean
    ):
        errors.append(
            f"{relative}: GUI may import camera adapter read contracts, not the adapter module"
        )
    return errors


def composition_boundary_errors(
    relative: Path, owner: str, source_module: str, source: str
) -> list[str]:
    modules = referenced_modules(source)
    errors = []
    if owner == "gui":
        for module in sorted(modules & {"adapters", "bootstrap", "builtin_operators", "lifecycle"}):
            errors.append(f"{relative}: GUI production must not depend on crate::{module}")
        application_names = {"true_strike_application"}
        application_names.update(
            re.findall(
                r"\buse\s+true_strike_application\s+as\s+([A-Za-z_]\w*)\s*;",
                source,
            )
        )
        application_path = "|".join(re.escape(name) for name in sorted(application_names))
        clean = without_comments_and_literals(source)
        if re.search(
            rf"\b(?:{application_path})\s*::\s*(?:\{{[^;]*\b)?(?:composition|test_support)\b",
            clean,
        ):
            errors.append(
                f"{relative}: GUI production must not depend on application composition/test support"
            )
        for capability in (
            "AppControllerShutdownDependencies",
            "CameraSessionDependencies",
            "spawn_app_controller",
            "latest_frame_store",
            "latest_frame_store_with_shutdown",
            "LatestFrameWriter",
            "LatestFrameShutdown",
            "CameraDeviceFactory",
            "CameraDevice",
            "CameraActor",
            "CameraActorClient",
            "CameraActorShutdown",
            "spawn_camera_actor",
            "InspectionActorClient",
            "InspectionActorHandle",
            "InspectionWorker",
            "SchemeManager",
        ):
            if re.search(rf"\b{capability}\b", clean):
                errors.append(
                    f"{relative}: GUI must not acquire composition capability '{capability}'"
                )
    if source_module not in {"bootstrap", "lib", "main"} and "bootstrap" in modules:
        errors.append(f"{relative}: lower production module must not depend on crate::bootstrap")
    return errors


def operator_id_boundary_errors(relative: Path, owner: str, source: str) -> list[str]:
    errors = []
    if owner not in {"gui", "application", "authoring_adapters", "bin"}:
        return errors
    for offset, _operator_id in operator_id_literals(source):
        line = source.count("\n", 0, offset) + 1
        errors.append(
            f"{relative}:{line}: {owner} must use the authoritative built-in operator ID, "
            "not a duplicate literal"
        )
    return errors


def check(root: Path) -> list[str]:
    source_sets = [
        (root / "src", None, None, Path()),
        (
            root / "crates/true-strike-domain/src",
            "domain",
            "domain",
            Path("crates/true-strike-domain/src"),
        ),
        (
            root / "crates/true-strike-vision/src",
            "vision",
            "shape",
            Path("crates/true-strike-vision/src"),
        ),
        (
            root / "crates/true-strike-inspection/src",
            "inspection",
            None,
            Path("crates/true-strike-inspection/src"),
        ),
        (
            root / "crates/true-strike-application/src",
            "application",
            None,
            Path("crates/true-strike-application/src"),
        ),
        (
            root / "crates/true-strike-adapters/src",
            "adapters",
            None,
            Path("crates/true-strike-adapters/src"),
        ),
        (
            root / "crates/true-strike-gui/src",
            "gui",
            None,
            Path("crates/true-strike-gui/src"),
        ),
        (
            root / "crates/true-strike-bin/src",
            None,
            None,
            Path("crates/true-strike-bin/src"),
        ),
        (
            root / "crates/true-strike-tools/src",
            "tools",
            None,
            Path("crates/true-strike-tools/src"),
        ),
    ]
    errors: list[str] = workspace_manifest_errors(root)
    for src, forced_owner, forced_module, display_prefix in source_sets:
        if not src.is_dir():
            continue
        for path, local_relative in production_files(src):
            relative = display_prefix / local_relative
            owner = forced_owner or source_group(local_relative)
            if owner is None:
                top = (
                    local_relative.parts[0]
                    if len(local_relative.parts) > 1
                    else local_relative.stem
                )
                errors.append(
                    f"{relative}: unknown production module '{top}'; add it to MODULE_GROUP"
                )
                continue
            source_module = forced_module or (
                local_relative.parts[0]
                if len(local_relative.parts) > 1
                else local_relative.stem
            )
            if forced_owner == "domain" and local_relative.name in {
                "execution_contracts.rs",
                "descriptor.rs",
            }:
                source_module = "execution_contracts"
            source = production_source(path.read_text(encoding="utf-8"))
            if owner == "gui":
                errors.extend(gui_boundary_errors(relative, source))
                errors.extend(gui_camera_boundary_errors(relative, source))
            errors += composition_boundary_errors(relative, owner, source_module, source)
            errors.extend(operator_id_boundary_errors(relative, owner, source))
            referenced = (
                referenced_inspection_modules(source)
                if forced_owner == "inspection"
                else referenced_modules(source)
            )
            for module in sorted(referenced):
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
                if source_module == "scheme_config" and module in {
                    "builtin_operators",
                    "inspection_plan",
                    "inspection",
                    "shape",
                    "config",
                }:
                    errors.append(
                        f"{relative}: scheme config must not depend on {module} "
                        f"(crate::{module})"
                    )
                    continue
                if source_module == "builtin_operators" and module in {
                    "inspection_plan",
                    "inspection",
                }:
                    errors.append(
                        f"{relative}: builtin operators must not depend on {module} "
                        f"(inspection facade {module})"
                    )
                    continue
                if source_module == "inspection_plan" and module == "inspection":
                    errors.append(
                        f"{relative}: inspection plan must not depend on inspection runtime"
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
                if local_relative.as_posix() == "app_controller/snapshot.rs" and module in {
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
                key = (local_relative.as_posix(), module)
                if key not in BASELINE_EXCEPTIONS:
                    errors += [f"{relative}: {owner} must not depend on {target} (crate::{module})"]
    return errors


def self_test() -> list[str]:
    """Exercise positive and negative checks in isolated temporary repositories."""
    cases = {
        "GUI color ID literal": ({"gui/form.rs": 'const ID: &str = "color_mean_match";'}, True),
        "GUI shape ID raw literal": ({"gui.rs": 'const ID: &str = r#"shape_template_match"#;'}, True),
        "GUI test ID literal excluded": ({"gui.rs": '#[cfg(test)] const ID: &str = "color_mean_match";'}, False),
        "application ID literal": ({"application/service.rs": 'const ID: &str = "color_mean_match";'}, True),
        "application test ID literal excluded": ({"application/service.rs": '#[cfg(test)] const ID: &str = "color_mean_match";'}, False),
        "authoring adapter ID literal": ({"adapters/authoring.rs": 'const ID: &str = "shape_template_match";'}, True),
        "authoring adapter test ID literal excluded": ({"adapters/authoring.rs": '#[cfg(test)] const ID: &str = "shape_template_match";'}, False),
        "binary ID literal": ({"main.rs": 'const ID: &str = "color_mean_match";'}, True),
        "binary test ID literal excluded": ({"main.rs": '#[cfg(test)] const ID: &str = "color_mean_match";'}, False),
        "ID literals in comments excluded": ({"main.rs": '// "color_mean_match"\n/* r#"shape_template_match"# */'}, False),
        "GUI mutation construction": ({"gui/edit.rs": 'fn edit() { DraftMutation::SetName(name); }'}, True),
        "GUI parameter parsing": ({"gui/form.rs": 'fn read(value: ParameterValue) {}'}, True),
        "GUI authoring capability": ({"gui.rs": 'fn capability() { let value = crate::application::editing::OperatorAuthoringCapability::ShapeTemplate; }'}, False),
        "GUI algorithm template type": ({"gui/form.rs": 'fn template(value: ShapeTemplate) {}'}, True),
        "GUI DTO consumption": ({"gui/form.rs": 'use crate::application::editing::EditorValues;'}, False),
        "GUI inline test excluded": ({"gui/form.rs": '#[cfg(test)] mod tests { const ID: &str = "color_mean_match"; use crate::builtin_operators::Color; }'}, False),
        "GUI application alias composition rejected": (
            {"gui/form.rs": "use true_strike_application as app; fn bad() { app::composition::spawn(); }"},
            True,
        ),
        "GUI grouped composition import rejected": (
            {"gui/form.rs": "use true_strike_application::{application, composition as wiring};"},
            True,
        ),
        "GUI grouped alias test support import rejected": (
            {"gui/form.rs": "use true_strike_application as app; use app::{application, test_support as fixtures};"},
            True,
        ),
        "GUI re-exported shutdown capability rejected": (
            {"gui/form.rs": "use crate::app_controller::actor::{AppControllerShutdownDependencies as Handles};"},
            True,
        ),
        "GUI grouped application ports allowed": (
            {"gui/form.rs": "use true_strike_application::{application, app_controller};"},
            False,
        ),
        "GUI production after test is checked": ({"gui/form.rs": '#[cfg(test)] fn fixture() {} const ID: &str = "shape_template_match";'}, True),
        "lifetime does not hide dependency": (
            {"domain.rs": "fn borrow<'a>(value: &'a crate::gui::View) -> &'a crate::gui::View { value }"},
            True,
        ),
        "character literal is ignored": (
            {"domain.rs": "const APOSTROPHE: char = '\\''; const BRACE: char = '{';"},
            False,
        ),
        "cfg test field excluded": (
            {"application.rs": "struct Values { #[cfg(test)] fixture: Result<crate::gui::View, crate::gui::View>, production: crate::domain::Frame } impl Values { fn frame(&self) -> Option<crate::domain::Frame> { None } }"},
            False,
        ),
        "cfg test-support item excluded": (
            {"application.rs": '#[cfg(any(test, feature = "test-support"))] fn fixture() -> crate::shape::Template { todo!() } use crate::domain::Frame;'},
            False,
        ),
        "cfg test generic-return function excluded": (
            {"application.rs": "#[cfg(test)] fn fixture() -> Result<crate::gui::View, crate::adapters::Camera> { todo!() } use crate::domain::Frame;"},
            False,
        ),
        "cfg test nested use excluded": (
            {"application.rs": "#[cfg(test)] use crate::{gui::{View, Widget}, adapters::Camera}; use crate::domain::Frame;"},
            False,
        ),
        "production field after cfg test field is checked": (
            {"application.rs": "struct Values { #[cfg(test)] fixture: crate::domain::Frame, production: crate::gui::View }"},
            True,
        ),
        "production impl after cfg test field is checked": (
            {"application.rs": "struct Values { #[cfg(test)] fixture: crate::domain::Frame, production: crate::domain::Frame } impl Values { fn view(&self) -> Option<crate::gui::View> { None } }"},
            True,
        ),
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
        "inspection crate runtime cannot depend on config domain": (
            {
                "crates/true-strike-inspection/src/inspection/core.rs":
                    "use crate::scheme_config::ExpressionValue;\n"
            },
            True,
        ),
        "inspection crate config cannot depend on runtime": (
            {
                "crates/true-strike-inspection/src/scheme_config/model.rs":
                    "use crate::inspection::result::InspectionError;\n"
            },
            True,
        ),
        "builtin operators cannot depend on plan through nested facade": (
            {
                "crates/true-strike-inspection/src/builtin_operators/color.rs":
                    "use crate::{plan::{InspectionPlan as Plan}, config::StageConfig};\n"
            },
            True,
        ),
        "builtin operators cannot depend on runtime through crate alias": (
            {
                "crates/true-strike-inspection/src/builtin_operators/color.rs":
                    "use true_strike_inspection as inspection_crate; use inspection_crate::runtime as execution;\n"
            },
            True,
        ),
        "inspection plan cannot depend on runtime facade": (
            {
                "crates/true-strike-inspection/src/inspection_plan/model.rs":
                    "use true_strike_inspection::runtime::InspectionActorClient;\n"
            },
            True,
        ),
        "plan may depend on builtin operators": (
            {
                "crates/true-strike-inspection/src/inspection_plan/model.rs":
                    "use crate::operators::color_mean_match::descriptor;\n"
            },
            False,
        ),
        "runtime may depend on plan and domain contracts": (
            {
                "crates/true-strike-inspection/src/inspection/core.rs":
                    "use crate::plan::InspectionPlan; use true_strike_domain::{Frame, execution_contracts::OperatorOutcome};\n"
            },
            False,
        ),
        "runtime cannot depend on builtin operators through crate alias": (
            {
                "crates/true-strike-inspection/src/inspection/core.rs":
                    "use true_strike_inspection as inspection_crate; use inspection_crate::operators::color_mean_match;\n"
            },
            True,
        ),
        "snapshot cannot depend on builtin projectors": (
            {"app_controller/snapshot.rs": "use crate::builtin_operators::color_mean_match;\n"},
            True,
        ),
        "GUI bootstrap qualified reference": ({"gui.rs": "fn run() { crate::bootstrap::run(); }"}, True),
        "GUI application composition facade": ({"gui.rs": "use true_strike_application::composition::spawn_app_controller;"}, True),
        "GUI application test support facade": ({"gui.rs": "use true_strike_application::test_support::FakeCameraFactory;"}, True),
        "GUI lifecycle nested import": ({"gui.rs": "use crate::{lifecycle::Runtime, domain::Frame};"}, True),
        "GUI adapter reexport": ({"gui.rs": "pub use crate::adapters::presentation::View;"}, True),
        "GUI builtin nested import": ({"gui.rs": "use crate::{builtin_operators::registry, domain::Frame};"}, True),
        "GUI camera summary read contract": ({"gui.rs": "use crate::camera::adapter::CameraDeviceSummary;"}, False),
        "GUI camera error read contracts": ({"gui.rs": "use crate::camera::adapter::{CameraEnumerationError, CameraOpenError};"}, False),
        "GUI camera factory import": ({"gui.rs": "use crate::camera::adapter::CameraDeviceFactory;"}, True),
        "GUI camera factory qualified reference": ({"gui.rs": "fn use_factory(_: &dyn crate::camera::adapter::CameraDeviceFactory) {}"}, True),
        "GUI camera factory nested import": ({"gui.rs": "use crate::{camera::adapter::{CameraDeviceSummary, CameraDeviceFactory}, domain::Frame};"}, True),
        "GUI camera adapter module alias": ({"gui.rs": "use crate::camera::adapter as camera_adapter;"}, True),
        "GUI production camera implementation": ({"gui.rs": "use crate::camera::nokhwa_adapter::NokhwaCameraFactory;"}, True),
        "GUI production camera root import": ({"gui.rs": "use crate::camera::NokhwaCameraFactory;"}, True),
        "GUI production camera root alias": ({"gui.rs": "use crate::camera::NokhwaCameraFactory as Factory;"}, True),
        "GUI production camera root nested import": ({"gui.rs": "use crate::{camera::{CameraDeviceSummary, NokhwaCameraFactory}, domain::Frame};"}, True),
        "GUI production camera root qualified reference": ({"gui.rs": "fn run() { crate::camera::NokhwaCameraFactory::new(); }"}, True),
        "GUI camera root read contracts": ({"gui.rs": "use crate::camera::{CameraDeviceSummary, CameraEnumerationError, CameraOpenError};"}, False),
        "GUI frame store constructor alias rejected": (
            {"gui.rs": "use true_strike_application::frame_store as frames; use frames::latest_frame_store as make_store;"},
            True,
        ),
        "GUI shutdown handle re-export alias rejected": (
            {"gui.rs": "pub use true_strike_application::frame_store::LatestFrameShutdown as FrameCleanup;"},
            True,
        ),
        "GUI scheme ownership constructor rejected": (
            {"gui.rs": "use true_strike_application::scheme::SchemeManager as Schemes;"},
            True,
        ),
        "GUI application port and latest reader allowed": (
            {"gui.rs": "use true_strike_application::{application::runtime::ApplicationPort, frame_store::LatestFrameReader};"},
            False,
        ),
        "lower production bootstrap import": ({"application/service.rs": "use crate::bootstrap::Launcher;"}, True),
        "same-group logging bootstrap import": ({"logging.rs": "use crate::bootstrap::Launcher;"}, True),
        "unknown top-level module": ({"unclassified.rs": "pub struct Value;\n"}, True),
        "comments and strings ignored": (
            {"domain.rs": '// crate::gui::View\nconst TEXT: &str = "crate::gui::View";\n'},
            False,
        ),
    }
    failures: list[str] = []
    lifecycle_exceptions = sorted(
        path for path, module in BASELINE_EXCEPTIONS if module == "lifecycle"
    )
    if lifecycle_exceptions:
        failures.append(
            f"obsolete lifecycle baseline exceptions remain: {lifecycle_exceptions}"
        )
    manifest_cases = {
        "renamed tools dev dependency": (
            {"dev-dependencies": {"fixtures": {"package": "true-strike-tools", "workspace": True}}},
            {"fixtures": {"package": "true-strike-tools", "path": "tools"}},
            True,
        ),
        "workspace inherited qualification feature in build dependency": (
            {"build-dependencies": {"vision_alias": {"workspace": True}}},
            {"vision_alias": {"package": "true-strike-vision", "features": ["qualification-support"]}},
            True,
        ),
        "target dependency qualification feature": (
            {"target": {"cfg(unix)": {"dependencies": {"true-strike-inspection": {"features": ["qualification-support"]}}}}},
            {},
            True,
        ),
        "renamed feature forwarding qualification support": (
            {
                "dependencies": {"inspect": {"package": "true-strike-inspection"}},
                "features": {"diagnostics": ["inspect?/qualification-support"]},
            },
            {},
            True,
        ),
        "local diagnostics feature definition is legal": (
            {"features": {"qualification-support": [], "default": []}},
            {},
            False,
        ),
        "default activates local diagnostics": (
            {"features": {"qualification-support": [], "default": ["qualification-support"]}},
            {},
            True,
        ),
        "local feature chain activates diagnostics": (
            {"features": {"qualification-support": [], "default": ["local"], "local": ["qualification-support"]}},
            {},
            True,
        ),
        "ordinary test support forwarding is legal": (
            {
                "dev-dependencies": {"application": {"package": "true-strike-application", "features": ["test-support"]}},
                "features": {"test-support": ["application/test-support"]},
            },
            {},
            False,
        ),
    }
    for name, (manifest, workspace_dependencies, should_fail) in manifest_cases.items():
        errors = production_manifest_policy_errors(
            "crates/production", manifest, workspace_dependencies
        )
        if bool(errors) != should_fail:
            outcome = "failed" if errors else "passed"
            failures.append(f"manifest {name}: unexpectedly {outcome}: {errors}")
    with tempfile.TemporaryDirectory(prefix="check-architecture-") as directory:
        base = Path(directory)
        for index, (name, (files, should_fail)) in enumerate(cases.items()):
            root = base / str(index)
            src = root / "src"
            src.mkdir(parents=True)
            for relative, contents in files.items():
                relative_path = Path(relative)
                destination = (
                    root / relative_path
                    if relative_path.parts[0] == "crates"
                    else src / relative_path
                )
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
