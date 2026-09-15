//! Tool-only Shape qualification support, scheduled to leave the production library in v2.5 stage 7.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleManifest {
    pub schema_version: u32,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub id: String,
    pub group: SampleGroup,
    pub source_type: SourceType,
    pub path: String,
    pub sha256: String,
    pub dimensions: Dimensions,
    pub roi: Roi,
    pub expected_classification: ExpectedClassification,
    pub reason: String,
    pub capture: Option<CaptureMetadata>,
    #[serde(default)]
    pub template_reference: bool,
    #[serde(default)]
    pub source_png_sha256: Option<String>,
    #[serde(default)]
    pub conversion_command: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SampleGroup {
    Synthetic,
    Tuning,
    Qualification,
}

pub const QUALIFICATION_EXECUTIONS_CONSUMED_ERROR: &str =
    "qualification executions consumed; do not rerun";

#[must_use]
pub const fn group_execution_allowed(group: SampleGroup) -> bool {
    !matches!(group, SampleGroup::Qualification)
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    Synthetic,
    Real,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roi {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedClassification {
    Match,
    NoMatch,
    ExtractionNoEdges,
    ExtractionTooFewEdges,
    ExtractionTooManyEdges,
    /// Legacy classification retained only to read frozen pre-boundary-guard manifests.
    ExtractionTouchesRoiBorder,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureMetadata {
    pub device: String,
    pub mode: String,
    pub lighting: String,
    pub allowed_variation: String,
}

#[derive(Debug)]
pub enum ManifestError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Json(error) => write!(f, "invalid manifest JSON: {error}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ManifestError {}

pub fn check_manifest(path: &Path) -> Result<Vec<String>, ManifestError> {
    let manifest = load_manifest_metadata(path)?;
    validate_sample_files(
        &manifest,
        path.parent().unwrap_or_else(|| Path::new(".")),
        |_| true,
    )?;
    let mut report: Vec<_> = manifest
        .samples
        .iter()
        .map(|sample| format!("{}: manifest-valid, algorithm-not-run", sample.id))
        .collect();
    report.sort();
    Ok(report)
}

pub fn load_manifest_for_group(
    path: &Path,
    group: SampleGroup,
) -> Result<SampleManifest, ManifestError> {
    let manifest = load_manifest_metadata(path)?;
    validate_sample_files(
        &manifest,
        path.parent().unwrap_or_else(|| Path::new(".")),
        |sample| sample.group == group,
    )?;
    Ok(manifest)
}

fn load_manifest_metadata(path: &Path) -> Result<SampleManifest, ManifestError> {
    let bytes = fs::read(path).map_err(|source| ManifestError::Io {
        path: path.to_owned(),
        source,
    })?;
    let manifest: SampleManifest = serde_json::from_slice(&bytes).map_err(ManifestError::Json)?;
    validate_manifest_metadata(&manifest)?;
    Ok(manifest)
}

fn validate_manifest_metadata(manifest: &SampleManifest) -> Result<(), ManifestError> {
    if manifest.schema_version != 1 {
        return Err(ManifestError::Invalid("unsupported schema_version".into()));
    }
    let mut ids = BTreeSet::new();
    for sample in &manifest.samples {
        require(!sample.id.trim().is_empty(), "sample id is empty")?;
        require(
            ids.insert(&sample.id),
            &format!("duplicate sample id: {}", sample.id),
        )?;
        require(
            !sample.reason.trim().is_empty(),
            &format!("{} has empty reason", sample.id),
        )?;
        require(
            sample.dimensions.width > 0 && sample.dimensions.height > 0,
            &format!("{} has invalid dimensions", sample.id),
        )?;
        let right = sample.roi.x.checked_add(sample.roi.width);
        let bottom = sample.roi.y.checked_add(sample.roi.height);
        require(
            sample.roi.width > 0
                && sample.roi.height > 0
                && right.is_some_and(|v| v <= sample.dimensions.width)
                && bottom.is_some_and(|v| v <= sample.dimensions.height),
            &format!("{} has invalid ROI", sample.id),
        )?;
        require(
            sample.sha256.len() == 64
                && sample
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            &format!("{} has invalid SHA-256", sample.id),
        )?;
        if sample.source_type == SourceType::Real {
            let capture = sample.capture.as_ref().ok_or_else(|| {
                ManifestError::Invalid(format!("{} lacks real capture metadata", sample.id))
            })?;
            require(
                [
                    &capture.device,
                    &capture.mode,
                    &capture.lighting,
                    &capture.allowed_variation,
                ]
                .iter()
                .all(|v| !v.trim().is_empty()),
                &format!("{} has incomplete capture metadata", sample.id),
            )?;
        }
        if matches!(sample.group, SampleGroup::Synthetic) {
            require(
                sample.source_type == SourceType::Synthetic,
                &format!("{} synthetic group must have synthetic source", sample.id),
            )?;
        }
        let _ = sample.expected_classification;
    }
    for group in [SampleGroup::Synthetic, SampleGroup::Tuning] {
        let members = manifest
            .samples
            .iter()
            .filter(|sample| sample.group == group)
            .count();
        let references = manifest
            .samples
            .iter()
            .filter(|sample| sample.group == group && sample.template_reference)
            .count();
        if members > 0 {
            require(
                references == 1,
                "each runnable group must have exactly one template_reference",
            )?;
        }
    }
    require(
        manifest
            .samples
            .iter()
            .filter(|sample| sample.group == SampleGroup::Qualification)
            .all(|sample| !sample.template_reference),
        "qualification samples cannot be template references",
    )?;
    Ok(())
}

fn validate_sample_files(
    manifest: &SampleManifest,
    root: &Path,
    selected: impl Fn(&Sample) -> bool,
) -> Result<(), ManifestError> {
    for sample in manifest.samples.iter().filter(|sample| selected(sample)) {
        let file = root.join(&sample.path);
        let contents =
            fs::read(&file).map_err(|source| ManifestError::Io { path: file, source })?;
        let actual = format!("{:x}", Sha256::digest(contents));
        require(
            actual == sample.sha256,
            &format!("{} SHA-256 mismatch", sample.id),
        )?;
    }
    Ok(())
}

/// True only when every approved tuning ROI condition is satisfied.
pub const fn tuning_roi_candidate_is_valid(micro_matches: bool, square_touches: bool) -> bool {
    micro_matches && square_touches
}

fn require(condition: bool, message: &str) -> Result<(), ManifestError> {
    condition
        .then_some(())
        .ok_or_else(|| ManifestError::Invalid(message.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn sample(id: &str, path: &str, classification: &str) -> String {
        let digest = format!("{:x}", Sha256::digest(b"x"));
        format!(
            r#"{{"id":"{id}","group":"synthetic","source_type":"synthetic","path":"{path}","sha256":"{digest}","dimensions":{{"width":1,"height":1}},"roi":{{"x":0,"y":0,"width":1,"height":1}},"expected_classification":"{classification}","reason":"test","capture":null,"template_reference":{reference}}}"#,
            reference = id == "a"
        )
    }

    fn manifest(extra: &str) -> String {
        format!(
            r#"{{"schema_version":1,"samples":[{}{extra}]}}"#,
            sample("a", "a.bin", "match")
        )
    }

    #[test]
    fn accepts_closed_classifications_and_stably_sorts_multiple_report_lines() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.bin"), b"x").unwrap();
        fs::write(dir.path().join("b.bin"), b"x").unwrap();
        let classifications = [
            "match",
            "no_match",
            "extraction_no_edges",
            "extraction_too_few_edges",
            "extraction_too_many_edges",
            "extraction_touches_roi_border",
        ];
        for classification in classifications {
            let text = format!(
                r#"{{"schema_version":1,"samples":[{},{}]}}"#,
                sample("b", "b.bin", classification),
                sample("a", "a.bin", "match")
            );
            let path = dir.path().join("manifest.json");
            fs::write(&path, text).unwrap();
            assert_eq!(
                check_manifest(&path).unwrap(),
                [
                    "a: manifest-valid, algorithm-not-run",
                    "b: manifest-valid, algorithm-not-run"
                ]
            );
        }
    }

    #[test]
    fn rejects_missing_file_hash_mismatch_unknown_classification_and_duplicate_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        for (name, text) in [
            ("missing", manifest("")),
            (
                "hash",
                manifest("").replace(&format!("{:x}", Sha256::digest(b"x")), &"0".repeat(64)),
            ),
            (
                "classification",
                manifest("").replace("\"match\"", "\"unknown\""),
            ),
            (
                "duplicate",
                manifest(&format!(",{}", sample("a", "a.bin", "match"))),
            ),
        ] {
            if name != "missing" {
                fs::write(dir.path().join("a.bin"), b"x").unwrap();
            } else {
                let _ = fs::remove_file(dir.path().join("a.bin"));
            }
            let mut file = fs::File::create(&path).unwrap();
            file.write_all(text.as_bytes()).unwrap();
            assert!(check_manifest(&path).is_err(), "{name}");
        }
    }

    #[test]
    fn rejects_missing_reference_and_qualification_reference_leakage() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.bin"), b"x").unwrap();
        let path = dir.path().join("manifest.json");
        for (name, text) in [
            (
                "missing reference",
                manifest("").replace(
                    "\"template_reference\":true",
                    "\"template_reference\":false",
                ),
            ),
            (
                "qualification reference",
                manifest("").replace("\"group\":\"synthetic\"", "\"group\":\"qualification\""),
            ),
        ] {
            fs::write(&path, text).unwrap();
            let error = check_manifest(&path).unwrap_err().to_string();
            assert!(error.contains("reference"), "{name}: {error}");
        }
    }

    #[test]
    fn tuning_group_isolates_files_but_still_validates_qualification_metadata() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("tuning.bin"), b"x").unwrap();
        let tuning = sample("a", "tuning.bin", "match")
            .replace("\"group\":\"synthetic\"", "\"group\":\"tuning\"")
            .replace("\"source_type\":\"synthetic\"", "\"source_type\":\"real\"")
            .replace("\"capture\":null", "\"capture\":{\"device\":\"d\",\"mode\":\"m\",\"lighting\":\"l\",\"allowed_variation\":\"v\"}");
        let qualification = sample("q", "must-not-open.bin", "match")
            .replace("\"group\":\"synthetic\"", "\"group\":\"qualification\"")
            .replace("\"source_type\":\"synthetic\"", "\"source_type\":\"real\"")
            .replace("\"capture\":null", "\"capture\":{\"device\":\"d\",\"mode\":\"m\",\"lighting\":\"l\",\"allowed_variation\":\"v\"}");
        let path = dir.path().join("manifest.json");
        fs::write(
            &path,
            format!(r#"{{"schema_version":1,"samples":[{tuning},{qualification}]}}"#),
        )
        .unwrap();
        assert!(load_manifest_for_group(&path, SampleGroup::Tuning).is_ok());
        assert!(!dir.path().join("must-not-open.bin").exists());

        let leaked = fs::read_to_string(&path).unwrap().replacen(
            "\"template_reference\":false",
            "\"template_reference\":true",
            1,
        );
        fs::write(&path, leaked).unwrap();
        assert!(
            load_manifest_for_group(&path, SampleGroup::Tuning)
                .unwrap_err()
                .to_string()
                .contains("qualification samples cannot")
        );
    }

    #[test]
    fn shape_tuning_roi_predicate_requires_both_conditions() {
        assert!(tuning_roi_candidate_is_valid(true, true));
        assert!(!tuning_roi_candidate_is_valid(false, true));
        assert!(!tuning_roi_candidate_is_valid(true, false));
    }

    #[test]
    fn qualification_execution_is_permanently_closed_after_consumed_retry() {
        assert!(group_execution_allowed(SampleGroup::Synthetic));
        assert!(group_execution_allowed(SampleGroup::Tuning));
        assert!(!group_execution_allowed(SampleGroup::Qualification));
        assert_eq!(
            QUALIFICATION_EXECUTIONS_CONSUMED_ERROR,
            "qualification executions consumed; do not rerun"
        );
    }

    #[test]
    fn committed_manifest_covers_and_hashes_every_synthetic_fixture() {
        let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("tools crate must be nested under workspace crates")
            .join("tests/fixtures/shape");
        let manifest_path = fixture_dir.join("manifest.json");
        let report = check_manifest(&manifest_path).unwrap();
        let manifest: SampleManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        let manifest_paths: BTreeSet<_> = manifest
            .samples
            .iter()
            .filter(|sample| matches!(sample.group, SampleGroup::Synthetic))
            .map(|sample| sample.path.as_str())
            .collect();
        let fixture_paths: BTreeSet<_> = fs::read_dir(&fixture_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".pgm"))
            .collect();
        let manifest_path_strings: BTreeSet<_> = manifest_paths
            .iter()
            .map(|path| (*path).to_owned())
            .collect();

        assert_eq!(manifest_path_strings, fixture_paths);
        assert_eq!(report.len(), manifest_paths.len());
    }
}
