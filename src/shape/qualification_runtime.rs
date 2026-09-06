//! Tool-only Shape qualification runtime support, scheduled to leave the production library in v2.5 stage 7.

use std::time::{Duration, Instant};

use crate::{
    domain::{
        frame::{Frame, Rgb8Image},
        geometry::NormalizedRoi,
        id::FrameIdGenerator,
        limits::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH},
        time::UtcTimestamp,
    },
    execution_contracts::CancellationTrigger,
};

use super::{
    distance::{DistanceCheckpoint, DistanceOutcome, distance_transform_with_hook},
    matching::{
        MatchParameters, MatchingCheckpoint, MatchingOutcome, match_shape_template,
        match_shape_template_with_hook,
    },
    preprocess::{
        EdgeThresholds, ExtractionOutcome, PreprocessCheckpoint, extract_shape_template_with_hook,
    },
    template::{EdgePoint, MAX_EDGE_POINTS, ShapeTemplate},
};

pub const MAX_WORKLOAD_WIDTH: usize = MAX_FRAME_WIDTH as usize;
pub const MAX_WORKLOAD_HEIGHT: usize = MAX_FRAME_HEIGHT as usize;
pub const MAX_TRANSLATION: u8 = 16;
pub const MAX_ROTATION_DEG: f64 = 8.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceBytes {
    pub gray: usize,
    pub smooth: usize,
    pub gradient_direction_nms: usize,
    pub edges: usize,
    pub distance: usize,
    pub candidates: usize,
    pub reverse_marks: usize,
    pub peak: usize,
}

/// Conservative peak based on the concrete element widths used by the prototype.
pub const fn resource_bytes(width: usize, height: usize, points: usize) -> ResourceBytes {
    let pixels = width * height;
    let gray = pixels; // Vec<u8>
    let smooth = pixels * 2; // horizontal u16, then output u8 (conservative overlap)
    let gradient_direction_nms = pixels * 5; // magnitude u16 + direction u8 + NMS u16
    let edges = pixels * (1 + core::mem::size_of::<usize>()); // flags + worst-case queue
    let distance = pixels; // Vec<u8>
    let candidates = 16_384 * 64; // conservative records and dedup storage
    let reverse_marks = pixels + points * 8; // marks plus transformed (i32, i32) points
    ResourceBytes {
        gray,
        smooth,
        gradient_direction_nms,
        edges,
        distance,
        candidates,
        reverse_marks,
        peak: gray
            + smooth
            + gradient_direction_nms
            + edges
            + distance
            + candidates
            + reverse_marks,
    }
}

pub fn run_max_workload() -> Result<(Duration, MatchingOutcome), String> {
    let (frame, template) = maximum_fixture()?;
    let parameters = MatchParameters {
        maximum_translation_x_px: MAX_TRANSLATION,
        maximum_translation_y_px: MAX_TRANSLATION,
        maximum_rotation_deg: MAX_ROTATION_DEG,
        ..MatchParameters::default()
    };
    let started = Instant::now();
    let outcome = match_shape_template(
        &frame,
        full_roi(),
        &template,
        EdgeThresholds::default(),
        parameters,
        None,
    );
    Ok((started.elapsed(), outcome))
}

pub fn measure_cancellation() -> Result<Vec<(&'static str, Duration)>, String> {
    let (frame, template) = maximum_fixture()?;
    let mut results = Vec::new();
    for target in [
        PreprocessCheckpoint::RoiRows,
        PreprocessCheckpoint::HorizontalSmoothRows,
        PreprocessCheckpoint::VerticalSmoothRows,
        PreprocessCheckpoint::SobelNmsRows,
        PreprocessCheckpoint::HysteresisQueue,
        PreprocessCheckpoint::BeforeTemplate,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let mut injected = None;
        let outcome = extract_shape_template_with_hook(
            &frame,
            full_roi(),
            EdgeThresholds::default(),
            Some(&observer),
            &mut |seen| {
                if seen == target && injected.is_none() {
                    trigger.cancel();
                    injected = Some(Instant::now());
                }
            },
        );
        if !matches!(outcome, ExtractionOutcome::Cancelled) {
            return Err(format!("preprocess {target:?} published a result"));
        }
        results.push((
            preprocess_name(target),
            injected
                .ok_or("preprocess checkpoint not reached")?
                .elapsed(),
        ));
    }
    let edges = vec![false; MAX_WORKLOAD_WIDTH * MAX_WORKLOAD_HEIGHT];
    for target in [
        DistanceCheckpoint::ForwardRows,
        DistanceCheckpoint::ReverseRows,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let mut injected = None;
        let outcome = distance_transform_with_hook(
            &edges,
            MAX_WORKLOAD_WIDTH,
            MAX_WORKLOAD_HEIGHT,
            Some(&observer),
            &mut |seen| {
                if seen == target && injected.is_none() {
                    trigger.cancel();
                    injected = Some(Instant::now());
                }
            },
        );
        if !matches!(outcome, DistanceOutcome::Cancelled) {
            return Err(format!("distance {target:?} published a result"));
        }
        results.push((
            distance_name(target),
            injected.ok_or("distance checkpoint not reached")?.elapsed(),
        ));
    }
    for target in [
        MatchingCheckpoint::SearchCandidates,
        MatchingCheckpoint::ReverseCandidate,
        MatchingCheckpoint::BeforeOutput,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let mut injected = None;
        let outcome = match_shape_template_with_hook(
            &frame,
            full_roi(),
            &template,
            EdgeThresholds::default(),
            MatchParameters::default(),
            Some(&observer),
            &mut |seen| {
                if seen == target && injected.is_none() {
                    trigger.cancel();
                    injected = Some(Instant::now());
                }
            },
        );
        if !matches!(outcome, MatchingOutcome::Cancelled) {
            return Err(format!("matching {target:?} published a result"));
        }
        results.push((
            matching_name(target),
            injected.ok_or("matching checkpoint not reached")?.elapsed(),
        ));
    }
    Ok(results)
}

fn maximum_fixture() -> Result<(Frame, ShapeTemplate), String> {
    let mut bytes = vec![0_u8; MAX_WORKLOAD_WIDTH * MAX_WORKLOAD_HEIGHT * 3];
    for y in 0..MAX_WORKLOAD_HEIGHT {
        for x in 0..MAX_WORKLOAD_WIDTH {
            let in_bar = (100..1180).contains(&x) && (200..220).contains(&y);
            let value = if in_bar { 224 } else { 32 };
            bytes[(y * MAX_WORKLOAD_WIDTH + x) * 3..][..3].fill(value);
        }
    }
    let image = Rgb8Image::try_from_packed_bytes(
        MAX_WORKLOAD_WIDTH as u32,
        MAX_WORKLOAD_HEIGHT as u32,
        bytes,
    )
    .map_err(|e| format!("image: {e:?}"))?;
    let frame = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        image,
    );
    let mut points = Vec::with_capacity(MAX_EDGE_POINTS);
    'rows: for y in (8..MAX_WORKLOAD_HEIGHT - 8).step_by(4) {
        for x in (8..MAX_WORKLOAD_WIDTH - 8).step_by(4) {
            points.push(EdgePoint {
                x: x as u16,
                y: y as u16,
            });
            if points.len() == MAX_EDGE_POINTS {
                break 'rows;
            }
        }
    }
    let template = ShapeTemplate::new(
        MAX_WORKLOAD_WIDTH as u16,
        MAX_WORKLOAD_HEIGHT as u16,
        points,
    )
    .map_err(|e| format!("template: {e:?}"))?;
    Ok((frame, template))
}

const fn full_roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    }
}
const fn preprocess_name(v: PreprocessCheckpoint) -> &'static str {
    match v {
        PreprocessCheckpoint::RoiRows => "roi_rows",
        PreprocessCheckpoint::HorizontalSmoothRows => "horizontal_smooth",
        PreprocessCheckpoint::VerticalSmoothRows => "vertical_smooth",
        PreprocessCheckpoint::SobelNmsRows => "sobel_nms",
        PreprocessCheckpoint::HysteresisQueue => "hysteresis",
        PreprocessCheckpoint::BeforeTemplate => "before_template",
    }
}
const fn distance_name(v: DistanceCheckpoint) -> &'static str {
    match v {
        DistanceCheckpoint::ForwardRows => "distance_forward",
        DistanceCheckpoint::ReverseRows => "distance_reverse",
    }
}
const fn matching_name(v: MatchingCheckpoint) -> &'static str {
    match v {
        MatchingCheckpoint::SearchCandidates => "search_batch",
        MatchingCheckpoint::ReverseCandidate => "reverse_candidate",
        MatchingCheckpoint::BeforeOutput => "before_output",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maximum_fixture_uses_all_approved_limits() {
        let (_, t) = maximum_fixture().unwrap();
        assert_eq!(
            (
                t.canonical_width(),
                t.canonical_height(),
                t.edge_points().len()
            ),
            (1280, 720, 8192)
        );
        assert_eq!((MAX_TRANSLATION, MAX_ROTATION_DEG), (16, 8.0));
    }
    #[test]
    fn resource_formula_is_cross_checked() {
        let r = resource_bytes(1280, 720, 8192);
        assert_eq!(r.gray, 921_600);
        assert_eq!(r.distance, 921_600);
        assert_eq!(r.reverse_marks, 987_136);
        assert_eq!(
            r.peak,
            r.gray
                + r.smooth
                + r.gradient_direction_nms
                + r.edges
                + r.distance
                + r.candidates
                + r.reverse_marks
        );
    }
    #[test]
    fn cancellation_covers_every_approved_class_without_partial_results() {
        let names: Vec<_> = measure_cancellation()
            .unwrap()
            .into_iter()
            .map(|v| v.0)
            .collect();
        assert_eq!(names.len(), 11);
        assert!(names.contains(&"distance_forward") && names.contains(&"before_output"));
    }
}
