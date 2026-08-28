use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};

use sha2::{Digest, Sha256};

use true_strike::{
    domain::{frame::Frame, id::FrameIdGenerator, time::UtcTimestamp},
    scheme::operators::color_mean_match::NormalizedRoi,
    shape::{
        matching::{MatchParameters, MatchingOutcome, match_shape_template},
        netpbm::{parse_netpbm, read_netpbm},
        preprocess::{EdgeThresholds, ExtractionOutcome, extract_shape_template},
        qualification::{
            ExpectedClassification, QUALIFICATION_EXECUTIONS_CONSUMED_ERROR, Sample, SampleGroup,
            check_manifest, group_execution_allowed, load_manifest_for_group,
            tuning_roi_candidate_is_valid,
        },
        qualification_runtime::{measure_cancellation, resource_bytes, run_max_workload},
    },
};

mod shape_report_check;

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [flag, path] if flag == "--check-manifest" => check_manifest(Path::new(path))
            .map(|lines| {
                println!("shape qualification report (algorithm not run)");
                lines.into_iter().for_each(|line| println!("{line}"));
            })
            .map_err(|e| e.to_string()),
        [flag, group] if flag == "--group" && matches!(group.as_str(), "synthetic" | "tuning") => {
            run_group(group)
        }
        [flag, group] if flag == "--group" && group == "qualification" => {
            Err(QUALIFICATION_EXECUTIONS_CONSUMED_ERROR.into())
        }
        [flag] if flag == "--max-workload" => run_max_workload_cli(),
        [flag] if flag == "--cancellation" => run_cancellation_cli(),
        [flag] if flag == "--check-reports" => shape_report_check::check_reports(),
        _ => Err(
            "usage: shape_qualification (--check-manifest <path> | --group synthetic|tuning | --max-workload | --cancellation | --check-reports)"
                .into(),
        ),
    };
    if let Err(error) = result {
        eprintln!("shape qualification failed: {error}");
        std::process::exit(1);
    }
}

fn run_group(group_name: &str) -> Result<(), String> {
    let requested_group = match group_name {
        "synthetic" => SampleGroup::Synthetic,
        "tuning" => SampleGroup::Tuning,
        "qualification" => SampleGroup::Qualification,
        _ => unreachable!("group name validated above"),
    };
    if !group_execution_allowed(requested_group) {
        return Err(QUALIFICATION_EXECUTIONS_CONSUMED_ERROR.into());
    }
    let (manifest_path, group) = match group_name {
        "synthetic" => (
            PathBuf::from("tests/fixtures/shape/manifest.json"),
            SampleGroup::Synthetic,
        ),
        "tuning" => (
            PathBuf::from("data/git-no-track/shape/manifest.json"),
            SampleGroup::Tuning,
        ),
        "qualification" => (
            PathBuf::from("data/git-no-track/shape/manifest.json"),
            SampleGroup::Qualification,
        ),
        _ => return Err("unknown group".into()),
    };
    let manifest = load_manifest_for_group(&manifest_path, group).map_err(|e| e.to_string())?;
    let root = manifest_path.parent().unwrap();
    let mut samples: Vec<_> = manifest
        .samples
        .iter()
        .filter(|s| s.group == group)
        .collect();
    samples.sort_by_key(|s| &s.id);
    let tuning_manifest;
    let reference = if group == SampleGroup::Qualification {
        tuning_manifest = load_manifest_for_group(&manifest_path, SampleGroup::Tuning)
            .map_err(|e| e.to_string())?;
        tuning_manifest
            .samples
            .iter()
            .find(|s| s.id == "tuning-base" && s.template_reference)
            .ok_or("missing frozen tuning-base reference")?
    } else {
        samples
            .iter()
            .find(|s| s.template_reference)
            .copied()
            .ok_or("missing reference")?
    };
    let reference_frame = read_frame(root, reference)?;
    let thresholds = EdgeThresholds::default();
    let roi = match group {
        SampleGroup::Tuning => select_tuning_roi(root, &samples, &reference_frame, thresholds)?,
        SampleGroup::Qualification => inset_roi(4),
        SampleGroup::Synthetic => full_roi(),
    };
    let template = match extract_shape_template(&reference_frame, roi, thresholds, None) {
        ExtractionOutcome::Completed(template) => template,
        other => return Err(format!("reference extraction failed: {other:?}")),
    };
    println!(
        "group={group_name} reference={} low={} high={}",
        reference.id, thresholds.low, thresholds.high
    );
    println!(
        "manifest_sha256={:x} frozen_roi=({}, {}, {}, {}) max_match_distance=3.0 minimum_edge_coverage=0.77 maximum_missing_ratio=0.23 extra_coefficient=2.0",
        Sha256::digest(fs::read(&manifest_path).map_err(|e| e.to_string())?),
        4,
        4,
        567,
        567
    );
    let mut failures = Vec::new();
    for sample in samples {
        let frame = read_frame(root, sample)?;
        let started = Instant::now();
        let (actual, metrics) =
            classify_sample(&frame, sample, roi, &template.template, thresholds)?;
        let passed = actual == sample.expected_classification;
        println!(
            "{} expected={:?} actual={actual:?}{metrics} elapsed_ms={:.3} decision={}",
            sample.id,
            sample.expected_classification,
            started.elapsed().as_secs_f64() * 1000.0,
            if passed { "pass" } else { "fail" }
        );
        if !passed {
            failures.push(sample.id.as_str());
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("classification failures: {}", failures.join(", ")))
    }
}

fn classify_sample(
    frame: &Frame,
    sample: &Sample,
    roi: NormalizedRoi,
    template: &true_strike::shape::template::ShapeTemplate,
    thresholds: EdgeThresholds,
) -> Result<(ExpectedClassification, String), String> {
    if matches!(
        sample.expected_classification,
        ExpectedClassification::Match | ExpectedClassification::NoMatch
    ) {
        return match match_shape_template(
            frame,
            roi,
            template,
            thresholds,
            MatchParameters::default(),
            None,
        ) {
            MatchingOutcome::Completed(result) => Ok((
                if result.matched {
                    ExpectedClassification::Match
                } else {
                    ExpectedClassification::NoMatch
                },
                format!(
                    " score={:.6} tx={:.2} ty={:.2} rotation={:.2} coverage={:.6} missing={:.6} extra={:.6}",
                    result.score,
                    result.translation_x,
                    result.translation_y,
                    result.rotation_deg,
                    result.edge_coverage,
                    result.missing_ratio,
                    result.extra_edge_ratio
                ),
            )),
            other => Err(format!("{} matching failed: {other:?}", sample.id)),
        };
    }

    match extract_shape_template(frame, roi, thresholds, None) {
        ExtractionOutcome::Failed(error) => Ok((classification_for_error(error)?, String::new())),
        ExtractionOutcome::Completed(_) => {
            Err(format!("{} unexpectedly extracted a template", sample.id))
        }
        ExtractionOutcome::Cancelled => Err(format!("{} unexpectedly cancelled", sample.id)),
    }
}

fn classification_for_error(
    error: true_strike::shape::preprocess::ExtractionError,
) -> Result<ExpectedClassification, String> {
    use true_strike::shape::preprocess::ExtractionError;
    match error {
        ExtractionError::NoEdges => Ok(ExpectedClassification::ExtractionNoEdges),
        ExtractionError::TooFewEdges => Ok(ExpectedClassification::ExtractionTooFewEdges),
        ExtractionError::TooManyEdges => Ok(ExpectedClassification::ExtractionTooManyEdges),
        ExtractionError::EdgesTouchRoiBoundary => {
            Ok(ExpectedClassification::ExtractionTouchesRoiBorder)
        }
        other => Err(format!("unexpected extraction error: {other:?}")),
    }
}

fn select_tuning_roi(
    root: &Path,
    samples: &[&Sample],
    reference: &Frame,
    thresholds: EdgeThresholds,
) -> Result<NormalizedRoi, String> {
    let micro = samples
        .iter()
        .find(|s| s.id == "tuning-micro-move")
        .ok_or("missing tuning micro-move")?;
    let square = samples
        .iter()
        .find(|s| s.id == "tuning-square")
        .ok_or("missing tuning square")?;
    let micro_frame = read_frame(root, micro)?;
    let square_frame = read_frame(root, square)?;
    for inset in [4_u32, 8, 16, 24, 32, 48, 64] {
        let roi = inset_roi(inset);
        let ExtractionOutcome::Completed(template) =
            extract_shape_template(reference, roi, thresholds, None)
        else {
            println!("roi-attempt inset={inset} rejected=reference-extraction");
            continue;
        };
        let micro_matches = matches!(
            match_shape_template(&micro_frame, roi, &template.template, thresholds, MatchParameters::default(), None),
            MatchingOutcome::Completed(result) if result.matched
        );
        let square_touches = matches!(
            extract_shape_template(&square_frame, roi, thresholds, None),
            ExtractionOutcome::Failed(
                true_strike::shape::preprocess::ExtractionError::EdgesTouchRoiBoundary
            )
        );
        println!(
            "roi-attempt inset={inset} micro_match={micro_matches} square_touches={square_touches}"
        );
        if tuning_roi_candidate_is_valid(micro_matches, square_touches) {
            return Ok(roi);
        }
    }
    Err("approved ROI inset candidates exhausted".into())
}

fn inset_roi(inset: u32) -> NormalizedRoi {
    let side = 575.0;
    NormalizedRoi {
        x: f64::from(inset) / side,
        y: f64::from(inset) / side,
        width: (side - 2.0 * f64::from(inset)) / side,
        height: (side - 2.0 * f64::from(inset)) / side,
    }
}

fn read_frame(root: &Path, sample: &Sample) -> Result<Frame, String> {
    let bytes = read_netpbm(&root.join(&sample.path)).map_err(|e| e.to_string())?;
    let image = parse_netpbm(&bytes).map_err(|e| format!("{}: {e:?}", sample.id))?;
    if image.width().get() != sample.dimensions.width
        || image.height().get() != sample.dimensions.height
    {
        return Err(format!("{} dimensions differ from manifest", sample.id));
    }
    Ok(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        image,
    ))
}

const fn full_roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    }
}

fn run_max_workload_cli() -> Result<(), String> {
    let resources = resource_bytes(1280, 720, 8192);
    let (elapsed, outcome) = run_max_workload()?;
    println!(
        "mode=max-workload frame=1280x720 template_points=8192 translation=16x16 rotation_deg=8.0 elapsed_ms={:.3} outcome={outcome:?}",
        elapsed.as_secs_f64() * 1000.0
    );
    println!(
        "resources gray={} smooth={} gradient_direction_nms={} edges={} distance={} candidates={} reverse_marks={} conservative_peak={}",
        resources.gray,
        resources.smooth,
        resources.gradient_direction_nms,
        resources.edges,
        resources.distance,
        resources.candidates,
        resources.reverse_marks,
        resources.peak
    );
    if elapsed.as_secs() >= 30 {
        Err("30s maximum-workload gate failed".into())
    } else {
        Ok(())
    }
}

fn run_cancellation_cli() -> Result<(), String> {
    let measurements = measure_cancellation()?;
    let maximum = measurements
        .iter()
        .map(|(_, d)| *d)
        .max()
        .unwrap_or_default();
    for (name, latency) in measurements {
        println!(
            "checkpoint={name} latency_ms={:.3} partial_result=false",
            latency.as_secs_f64() * 1000.0
        );
    }
    println!(
        "max_latency_ms={:.3} target_ms=250 hard_gate_ms=10000",
        maximum.as_secs_f64() * 1000.0
    );
    if maximum.as_secs() >= 10 {
        Err("10s cancellation gate failed".into())
    } else {
        Ok(())
    }
}
