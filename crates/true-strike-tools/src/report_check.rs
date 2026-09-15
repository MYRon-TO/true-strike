use std::fs;

use crate::{
    qualification::{
        QUALIFICATION_EXECUTIONS_CONSUMED_ERROR, SampleGroup, SampleManifest,
        group_execution_allowed,
    },
    qualification_runtime::{MAX_ROTATION_DEG, MAX_TRANSLATION, resource_bytes},
};
use sha2::{Digest, Sha256};
use true_strike_vision::{
    codec::MAX_TEMPLATE_PARAMETER_ENCODED_LEN,
    matching::{EXTRA_EDGE_SCORE_COEFFICIENT, MatchParameters},
    preprocess::EdgeThresholds,
};

const SYNTHETIC_MANIFEST: &str = "tests/fixtures/shape/manifest.json";
const LOCAL_MANIFEST: &str = "data/git-no-track/shape/manifest.json";
const TUNING_REPORT: &str = "docs/plan/v2/qualification/shape-tuning-report.md";
const QUALIFICATION_REPORT: &str = "docs/plan/v2/qualification/shape-qualification-report.md";
const SAMPLE_REPORT: &str = "docs/plan/v2/qualification/shape-samples.md";
const LEGACY_SYNTHETIC_MANIFEST_SHA256: &str =
    "d5150730d7b3e9bed90e4998b8549c1e960968517388bf060d8f2bf8f3efe56b";

pub fn check_reports() -> Result<(), String> {
    let root = workspace_root();
    let synthetic = read(&root, SYNTHETIC_MANIFEST)?;
    let local = fs::read(root.join(LOCAL_MANIFEST)).map_err(|error| {
        format!(
            "required ignored qualification manifest is missing or unreadable: {LOCAL_MANIFEST}: {error}"
        )
    })?;
    let synthetic_hash = hash(&synthetic);
    let local_hash = hash(&local);
    let synthetic_manifest = parse_manifest(SYNTHETIC_MANIFEST, &synthetic)?;
    let local_manifest = parse_manifest(LOCAL_MANIFEST, &local)?;

    check_groups_and_references(&synthetic_manifest, &local_manifest)?;

    let tuning = read_text(&root, TUNING_REPORT)?;
    let qualification = read_text(&root, QUALIFICATION_REPORT)?;
    let samples = read_text(&root, SAMPLE_REPORT)?;
    require_contains(TUNING_REPORT, &tuning, LEGACY_SYNTHETIC_MANIFEST_SHA256)?;
    require_contains(TUNING_REPORT, &tuning, &local_hash)?;
    require_contains(SAMPLE_REPORT, &samples, &synthetic_hash)?;
    require_contains(SAMPLE_REPORT, &samples, &local_hash)?;
    require_contains(QUALIFICATION_REPORT, &qualification, &local_hash)?;
    check_frozen_constants(&tuning, &qualification)?;
    check_qualification_evidence(&qualification, &samples)?;
    check_performance_and_resources(&qualification)?;

    println!("shape qualification reports valid");
    println!("synthetic_manifest_sha256={synthetic_hash}");
    println!("local_manifest_sha256={local_hash}");
    println!("qualification_images_read=false qualification_executed=false");
    Ok(())
}

fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("tools crate must be nested under workspace crates")
        .to_owned()
}

fn read(root: &std::path::Path, path: &str) -> Result<Vec<u8>, String> {
    fs::read(root.join(path)).map_err(|error| format!("cannot read {path}: {error}"))
}

fn read_text(root: &std::path::Path, path: &str) -> Result<String, String> {
    fs::read_to_string(root.join(path)).map_err(|error| format!("cannot read {path}: {error}"))
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn parse_manifest(path: &str, bytes: &[u8]) -> Result<SampleManifest, String> {
    serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid manifest JSON in {path}: {error}"))
}

fn check_groups_and_references(
    synthetic: &SampleManifest,
    local: &SampleManifest,
) -> Result<(), String> {
    if synthetic.schema_version != 1 || local.schema_version != 1 {
        return Err("report manifests must use schema_version 1".into());
    }
    if synthetic
        .samples
        .iter()
        .any(|sample| sample.group != SampleGroup::Synthetic)
    {
        return Err("committed manifest must contain only synthetic samples".into());
    }
    let synthetic_refs: Vec<_> = synthetic
        .samples
        .iter()
        .filter(|sample| sample.template_reference)
        .collect();
    if synthetic_refs.len() != 1 || synthetic_refs[0].id != "synthetic-standard" {
        return Err("synthetic manifest must have only synthetic-standard as reference".into());
    }
    if !local
        .samples
        .iter()
        .any(|sample| sample.group == SampleGroup::Tuning)
        || !local
            .samples
            .iter()
            .any(|sample| sample.group == SampleGroup::Qualification)
        || local
            .samples
            .iter()
            .any(|sample| sample.group == SampleGroup::Qualification && sample.template_reference)
    {
        return Err("local manifest grouping/reference contract differs from reports".into());
    }
    let local_refs: Vec<_> = local
        .samples
        .iter()
        .filter(|sample| sample.template_reference)
        .collect();
    if local_refs.len() != 1 || local_refs[0].id != "tuning-base" {
        return Err("local manifest must have only tuning-base as reference".into());
    }
    Ok(())
}

fn check_frozen_constants(tuning: &str, qualification: &str) -> Result<(), String> {
    let thresholds = EdgeThresholds::default();
    require_equal("default low edge threshold", thresholds.low, 112)?;
    require_equal("default high edge threshold", thresholds.high, 224)?;
    let parameters = MatchParameters::default();
    require_equal(
        "default translation X",
        parameters.maximum_translation_x_px,
        15,
    )?;
    require_equal(
        "default translation Y",
        parameters.maximum_translation_y_px,
        15,
    )?;
    require_equal("default rotation", parameters.maximum_rotation_deg, 5.0)?;
    require_equal(
        "default match distance",
        parameters.maximum_match_distance,
        3.0,
    )?;
    require_equal("default coverage", parameters.minimum_edge_coverage, 0.77)?;
    require_equal(
        "default missing ratio",
        parameters.maximum_missing_ratio,
        0.23,
    )?;
    require_equal("extra-edge coefficient", EXTRA_EDGE_SCORE_COEFFICIENT, 2.0)?;
    require_equal(
        "template encoded length",
        MAX_TEMPLATE_PARAMETER_ENCODED_LEN,
        43_884,
    )?;

    for required in [
        "low edge threshold | 112 |",
        "high edge threshold | 224 |",
        "maximum match distance | 3.0 px |",
        "minimum edge coverage | 0.77 |",
        "maximum missing ratio | 0.23 |",
        "extra-edge score coefficient | 2.0 (unchanged) |",
        "maximum translation X/Y | 15 px / 15 px",
        "maximum rotation | 5.0°",
    ] {
        require_contains(TUNING_REPORT, tuning, required)?;
    }
    require_contains(
        QUALIFICATION_REPORT,
        qualification,
        "Frozen ROI: `(4,4,567,567)`; low/high `112/224`; maximum match distance `3.0`; minimum coverage `0.77`; maximum missing `0.23`; extra coefficient `2.0`",
    )?;
    require_contains(
        QUALIFICATION_REPORT,
        qualification,
        "Defaults are translation X/Y 15 px and rotation 5°, with hard caps 16 px and 8° respectively.",
    )?;
    Ok(())
}

fn check_qualification_evidence(report: &str, samples: &str) -> Result<(), String> {
    require_equal(
        "qualification execution gate",
        group_execution_allowed(SampleGroup::Qualification),
        false,
    )?;
    require_equal(
        "qualification execution error",
        QUALIFICATION_EXECUTIONS_CONSUMED_ERROR,
        "qualification executions consumed; do not rerun",
    )?;
    for required in [
        "First-run classification failed (2/4 passed).",
        "Authorized retry classification passed (4/4).",
        "single authorized retry",
        "No further retry or parameter adjustment is permitted.",
        "explicitly waived",
        "must not represent these measurements as reference-industrial-PC results",
        "qualification executions consumed; do not rerun",
    ] {
        require_contains(QUALIFICATION_REPORT, report, required)?;
    }
    require_contains(
        SAMPLE_REPORT,
        samples,
        "Both permitted qualification executions are consumed",
    )?;
    require_contains(SAMPLE_REPORT, samples, "must not be run again")?;
    Ok(())
}

fn check_performance_and_resources(report: &str) -> Result<(), String> {
    require_equal("hard maximum translation", MAX_TRANSLATION, 16)?;
    require_equal("hard maximum rotation", MAX_ROTATION_DEG, 8.0)?;
    require_equal(
        "maximum workload resource peak",
        resource_bytes(1280, 720, 8192).peak,
        18_624_512,
    )?;
    for required in [
        "release execution took **271.690 ms**, passing the 30 s current-machine gate",
        "Maximum **0.180 ms**, below the 250 ms target and 10 s hard gate",
        "conservative summed cross-check is **18,624,512 bytes**",
    ] {
        require_contains(QUALIFICATION_REPORT, report, required)?;
    }
    Ok(())
}

fn require_contains(path: &str, text: &str, required: &str) -> Result<(), String> {
    if text.contains(required) {
        Ok(())
    } else {
        Err(format!("{path} is inconsistent: missing {required:?}"))
    }
}

fn require_equal<T>(name: &str, actual: T, expected: T) -> Result<(), String>
where
    T: core::fmt::Debug + PartialEq,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "production {name} differs from frozen evidence: expected {expected:?}, got {actual:?}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_production_constants_match_frozen_limits() {
        assert_eq!(EdgeThresholds::default().low, 112);
        assert_eq!(EdgeThresholds::default().high, 224);
        let parameters = MatchParameters::default();
        assert_eq!(parameters.maximum_translation_x_px, 15);
        assert_eq!(parameters.maximum_translation_y_px, 15);
        assert_eq!(parameters.maximum_rotation_deg, 5.0);
        assert_eq!(parameters.maximum_match_distance, 3.0);
        assert_eq!(parameters.minimum_edge_coverage, 0.77);
        assert_eq!(parameters.maximum_missing_ratio, 0.23);
        assert_eq!(EXTRA_EDGE_SCORE_COEFFICIENT, 2.0);
        assert_eq!(MAX_TRANSLATION, 16);
        assert_eq!(MAX_ROTATION_DEG, 8.0);
        assert_eq!(resource_bytes(1280, 720, 8192).peak, 18_624_512);
        assert_eq!(MAX_TEMPLATE_PARAMETER_ENCODED_LEN, 43_884);
        assert!(!group_execution_allowed(SampleGroup::Qualification));
    }
}
