//! Deterministic coarse-to-fine bounded Chamfer matching.

use std::cmp::Ordering;

use crate::{
    domain::frame::Frame, inspection::cancellation::CancellationObserver,
    scheme::operators::color_mean_match::NormalizedRoi,
};

use super::{
    distance::{
        CHAMFER_AXIS_COST, DistanceMap, DistanceOutcome, MAX_DISTANCE_PX, distance_transform,
    },
    preprocess::{EdgeThresholds, ExtractionError, RasterizedEdges, preprocess_edges},
    template::{EdgePoint, MIN_EDGE_POINTS, ShapeTemplate},
};

const TOP_CANDIDATES: usize = 8;
const COVERAGE_DISTANCE: u8 = 2 * CHAMFER_AXIS_COST;
pub const EXTRA_EDGE_SCORE_COEFFICIENT: f64 = 2.0;
pub const MAX_TRANSLATION_PX: u8 = 16;
pub const MAX_ROTATION_DEG: f64 = 8.0;
pub const MAX_MATCH_DISTANCE_PX: f64 = 8.0;
pub const MAX_COVERAGE_RATIO: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchParameters {
    pub maximum_translation_x_px: u8,
    pub maximum_translation_y_px: u8,
    pub maximum_rotation_deg: f64,
    pub maximum_match_distance: f64,
    pub minimum_edge_coverage: f64,
    pub maximum_missing_ratio: f64,
}

impl Default for MatchParameters {
    fn default() -> Self {
        Self {
            maximum_translation_x_px: 15,
            maximum_translation_y_px: 15,
            maximum_rotation_deg: 5.0,
            maximum_match_distance: 3.0,
            minimum_edge_coverage: 0.77,
            maximum_missing_ratio: 0.23,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransformedPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchResult {
    pub matched: bool,
    pub score: f64,
    pub translation_x: f64,
    pub translation_y: f64,
    pub rotation_deg: f64,
    pub edge_coverage: f64,
    pub missing_ratio: f64,
    pub extra_edge_ratio: f64,
    pub transformed_template_points: Vec<TransformedPoint>,
    pub missing_template_points: Vec<TransformedPoint>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MatchingError {
    InvalidParameters,
    DimensionMismatch,
    Preprocess(ExtractionError),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatchingOutcome {
    Completed(MatchResult),
    Failed(MatchingError),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MatchingCheckpoint {
    SearchCandidates,
    ReverseCandidate,
    BeforeOutput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Candidate {
    tx: i16,
    ty: i16,
    rotation_quarters: i16,
}

#[derive(Clone, Copy, Debug)]
struct Measurement {
    candidate: Candidate,
    forward: f64,
    coverage: f64,
    missing: f64,
    extra: f64,
    score: f64,
}

pub fn match_shape_template(
    frame: &Frame,
    roi: NormalizedRoi,
    template: &ShapeTemplate,
    thresholds: EdgeThresholds,
    parameters: MatchParameters,
    cancellation: Option<&CancellationObserver>,
) -> MatchingOutcome {
    match_shape_template_with_hook(
        frame,
        roi,
        template,
        thresholds,
        parameters,
        cancellation,
        &mut |_| {},
    )
}

pub(crate) fn match_shape_template_with_hook(
    frame: &Frame,
    roi: NormalizedRoi,
    template: &ShapeTemplate,
    thresholds: EdgeThresholds,
    parameters: MatchParameters,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MatchingCheckpoint),
) -> MatchingOutcome {
    if !valid_parameters(parameters) {
        return MatchingOutcome::Failed(MatchingError::InvalidParameters);
    }
    let raster = match preprocess_edges(frame, roi, thresholds, cancellation, &mut |_| {}) {
        Ok(Some(raster)) => raster,
        Ok(None) => return MatchingOutcome::Cancelled,
        Err(error) => return MatchingOutcome::Failed(MatchingError::Preprocess(error)),
    };
    if raster.width != usize::from(template.canonical_width())
        || raster.height != usize::from(template.canonical_height())
    {
        return MatchingOutcome::Failed(MatchingError::DimensionMismatch);
    }
    match_edges(&raster, template, parameters, cancellation, hook)
}

fn match_edges(
    raster: &RasterizedEdges,
    template: &ShapeTemplate,
    p: MatchParameters,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MatchingCheckpoint),
) -> MatchingOutcome {
    if raster
        .edges
        .iter()
        .filter(|&&edge| edge)
        .take(MIN_EDGE_POINTS)
        .count()
        < MIN_EDGE_POINTS
    {
        let measurement = Measurement {
            candidate: Candidate {
                tx: 0,
                ty: 0,
                rotation_quarters: 0,
            },
            forward: 8.0,
            coverage: 0.0,
            missing: 1.0,
            extra: 0.0,
            score: 8.0,
        };
        return finish_result(measurement, false, template, None, cancellation, hook);
    }
    let DistanceOutcome::Completed(distance) =
        distance_transform(&raster.edges, raster.width, raster.height, cancellation)
    else {
        return MatchingOutcome::Cancelled;
    };
    let centroid = centroid(template.edge_points());
    let coarse = candidates(p, true);
    let mut measured = Vec::with_capacity(coarse.len());
    for (index, candidate) in coarse.into_iter().enumerate() {
        if index.is_multiple_of(8)
            && observe(MatchingCheckpoint::SearchCandidates, cancellation, hook)
        {
            return MatchingOutcome::Cancelled;
        }
        measured.push(measure_forward(
            candidate,
            template.edge_points(),
            centroid,
            &distance,
        ));
    }
    measured.sort_by(compare_forward);
    let seeds: Vec<_> = measured
        .iter()
        .take(TOP_CANDIDATES)
        .map(|item| item.candidate)
        .collect();
    let fine = refine_candidates(&seeds, p);
    let mut refined = Vec::with_capacity(fine.len());
    for (index, candidate) in fine.into_iter().enumerate() {
        if index.is_multiple_of(8)
            && observe(MatchingCheckpoint::SearchCandidates, cancellation, hook)
        {
            return MatchingOutcome::Cancelled;
        }
        refined.push(measure_forward(
            candidate,
            template.edge_points(),
            centroid,
            &distance,
        ));
    }
    refined.sort_by(compare_forward);
    let mut finalists: Vec<_> = refined.into_iter().take(TOP_CANDIDATES).collect();
    for item in &mut finalists {
        if observe(MatchingCheckpoint::ReverseCandidate, cancellation, hook) {
            return MatchingOutcome::Cancelled;
        }
        item.extra = reverse_extra(item.candidate, template.edge_points(), centroid, raster);
        item.score = (item.forward + EXTRA_EDGE_SCORE_COEFFICIENT * item.extra).min(8.0);
    }
    finalists.sort_by(compare_final);
    let measurement = finalists[0];
    let matched = measurement.score <= p.maximum_match_distance
        && measurement.coverage >= p.minimum_edge_coverage
        && measurement.missing <= p.maximum_missing_ratio;
    finish_result(
        measurement,
        matched,
        template,
        Some(&distance),
        cancellation,
        hook,
    )
}

fn finish_result(
    measurement: Measurement,
    matched: bool,
    template: &ShapeTemplate,
    distance: Option<&DistanceMap>,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MatchingCheckpoint),
) -> MatchingOutcome {
    if observe(MatchingCheckpoint::BeforeOutput, cancellation, hook) {
        return MatchingOutcome::Cancelled;
    }
    let center = centroid(template.edge_points());
    let mut transformed_template_points = Vec::with_capacity(template.edge_points().len());
    let mut missing_template_points = Vec::with_capacity(template.edge_points().len());
    for &point in template.edge_points() {
        let transformed = transformed(measurement.candidate, point, center);
        let output = TransformedPoint {
            x: transformed.0,
            y: transformed.1,
        };
        transformed_template_points.push(output);
        if distance.is_none_or(|map| !is_covered(map, transformed)) {
            missing_template_points.push(output);
        }
    }
    MatchingOutcome::Completed(MatchResult {
        matched,
        score: measurement.score,
        translation_x: f64::from(measurement.candidate.tx),
        translation_y: f64::from(measurement.candidate.ty),
        rotation_deg: f64::from(measurement.candidate.rotation_quarters) * 0.25,
        edge_coverage: measurement.coverage,
        missing_ratio: measurement.missing,
        extra_edge_ratio: measurement.extra,
        transformed_template_points,
        missing_template_points,
    })
}

fn valid_parameters(p: MatchParameters) -> bool {
    p.maximum_translation_x_px <= MAX_TRANSLATION_PX
        && p.maximum_translation_y_px <= MAX_TRANSLATION_PX
        && p.maximum_rotation_deg.is_finite()
        && (0.0..=MAX_ROTATION_DEG).contains(&p.maximum_rotation_deg)
        && p.maximum_match_distance.is_finite()
        && (0.0..=MAX_MATCH_DISTANCE_PX).contains(&p.maximum_match_distance)
        && p.minimum_edge_coverage.is_finite()
        && (0.0..=MAX_COVERAGE_RATIO).contains(&p.minimum_edge_coverage)
        && p.maximum_missing_ratio.is_finite()
        && (0.0..=MAX_COVERAGE_RATIO).contains(&p.maximum_missing_ratio)
}

fn candidates(p: MatchParameters, coarse: bool) -> Vec<Candidate> {
    let step = if coarse { 2 } else { 1 };
    let rotations = (p.maximum_rotation_deg.floor() as i16) * 4;
    let mut out = Vec::new();
    for rq in (-rotations..=rotations).step_by(if coarse { 4 } else { 1 }) {
        for ty in (-(i16::from(p.maximum_translation_y_px))..=i16::from(p.maximum_translation_y_px))
            .filter(|v| v % step == 0)
        {
            for tx in (-(i16::from(p.maximum_translation_x_px))
                ..=i16::from(p.maximum_translation_x_px))
                .filter(|v| v % step == 0)
            {
                out.push(Candidate {
                    tx,
                    ty,
                    rotation_quarters: rq,
                });
            }
        }
    }
    out.sort_by(candidate_cmp);
    out
}

fn refine_candidates(seeds: &[Candidate], p: MatchParameters) -> Vec<Candidate> {
    let mut fine = Vec::new();
    for seed in seeds {
        for rq in seed.rotation_quarters - 3..=seed.rotation_quarters + 3 {
            for ty in seed.ty - 1..=seed.ty + 1 {
                for tx in seed.tx - 1..=seed.tx + 1 {
                    let candidate = Candidate {
                        tx,
                        ty,
                        rotation_quarters: rq,
                    };
                    if within(candidate, p) {
                        fine.push(candidate);
                    }
                }
            }
        }
    }
    fine.sort_by(candidate_cmp);
    fine.dedup();
    fine
}

fn within(c: Candidate, p: MatchParameters) -> bool {
    c.tx.unsigned_abs() <= u16::from(p.maximum_translation_x_px)
        && c.ty.unsigned_abs() <= u16::from(p.maximum_translation_y_px)
        && f64::from(c.rotation_quarters.unsigned_abs()) * 0.25 <= p.maximum_rotation_deg
}
fn candidate_cmp(a: &Candidate, b: &Candidate) -> Ordering {
    let zero = |c: &Candidate| c.tx == 0 && c.ty == 0 && c.rotation_quarters == 0;
    (
        !zero(a),
        a.rotation_quarters.abs(),
        a.rotation_quarters,
        a.ty.abs(),
        a.ty,
        a.tx.abs(),
        a.tx,
    )
        .cmp(&(
            !zero(b),
            b.rotation_quarters.abs(),
            b.rotation_quarters,
            b.ty.abs(),
            b.ty,
            b.tx.abs(),
            b.tx,
        ))
}
fn compare_forward(a: &Measurement, b: &Measurement) -> Ordering {
    a.forward
        .total_cmp(&b.forward)
        .then_with(|| b.coverage.total_cmp(&a.coverage))
        .then_with(|| a.missing.total_cmp(&b.missing))
        .then_with(|| candidate_cmp(&a.candidate, &b.candidate))
}
fn compare_final(a: &Measurement, b: &Measurement) -> Ordering {
    a.score
        .total_cmp(&b.score)
        .then_with(|| b.coverage.total_cmp(&a.coverage))
        .then_with(|| a.missing.total_cmp(&b.missing))
        .then_with(|| a.extra.total_cmp(&b.extra))
        .then_with(|| candidate_cmp(&a.candidate, &b.candidate))
}

fn centroid(points: &[EdgePoint]) -> (f64, f64) {
    let (sx, sy) = points.iter().fold((0_u64, 0_u64), |(x, y), p| {
        (x + u64::from(p.x), y + u64::from(p.y))
    });
    (
        sx as f64 / points.len() as f64,
        sy as f64 / points.len() as f64,
    )
}
fn transformed(c: Candidate, point: EdgePoint, center: (f64, f64)) -> (i32, i32) {
    let angle = f64::from(c.rotation_quarters) * 0.25 * std::f64::consts::PI / 180.0;
    let (sin, cos) = angle.sin_cos();
    let dx = f64::from(point.x) - center.0;
    let dy = f64::from(point.y) - center.1;
    let x = dx * cos - dy * sin + center.0 + f64::from(c.tx);
    let y = dx * sin + dy * cos + center.1 + f64::from(c.ty);
    (round_away(x), round_away(y))
}
fn round_away(v: f64) -> i32 {
    if v >= 0.0 {
        (v + 0.5).floor() as i32
    } else {
        (v - 0.5).ceil() as i32
    }
}

fn distance_at(map: &DistanceMap, (x, y): (i32, i32)) -> u8 {
    if x >= 0 && y >= 0 && (x as usize) < map.width() && (y as usize) < map.height() {
        map.get(x as usize, y as usize)
    } else {
        MAX_DISTANCE_PX * CHAMFER_AXIS_COST
    }
}

fn is_covered(map: &DistanceMap, point: (i32, i32)) -> bool {
    distance_at(map, point) <= COVERAGE_DISTANCE
}

fn measure_forward(
    candidate: Candidate,
    points: &[EdgePoint],
    center: (f64, f64),
    map: &DistanceMap,
) -> Measurement {
    let mut sum = 0_u64;
    let mut covered = 0_usize;
    for &point in points {
        let (x, y) = transformed(candidate, point, center);
        let d = distance_at(map, (x, y));
        sum += u64::from(d);
        covered += usize::from(is_covered(map, (x, y)));
    }
    let coverage = covered as f64 / points.len() as f64;
    let forward = sum as f64 / points.len() as f64 / f64::from(CHAMFER_AXIS_COST);
    Measurement {
        candidate,
        forward,
        coverage,
        missing: 1.0 - coverage,
        extra: 0.0,
        score: forward,
    }
}

fn reverse_extra(
    candidate: Candidate,
    points: &[EdgePoint],
    center: (f64, f64),
    raster: &RasterizedEdges,
) -> f64 {
    let transformed: Vec<_> = points
        .iter()
        .map(|&point| transformed(candidate, point, center))
        .collect();
    let len = raster
        .width
        .checked_mul(raster.height)
        .expect("preprocessing validated raster dimensions");
    assert_eq!(len, raster.edges.len());
    let mut covered = vec![false; len];
    for &(point_x, point_y) in &transformed {
        for dy in -2_i32..=2 {
            for dx in -2_i32..=2 {
                let ax = dx.unsigned_abs();
                let ay = dy.unsigned_abs();
                if 3 * ax.max(ay) + ax.min(ay) > u32::from(COVERAGE_DISTANCE) {
                    continue;
                }
                let x = point_x + dx;
                let y = point_y + dy;
                if x >= 0 && y >= 0 && (x as usize) < raster.width && (y as usize) < raster.height {
                    covered[y as usize * raster.width + x as usize] = true;
                }
            }
        }
    }
    let min_x = (transformed.iter().map(|p| p.0).min().unwrap() - 2).max(0) as usize;
    let max_x = (transformed.iter().map(|p| p.0).max().unwrap() + 2).min(raster.width as i32 - 1);
    let min_y = (transformed.iter().map(|p| p.1).min().unwrap() - 2).max(0) as usize;
    let max_y = (transformed.iter().map(|p| p.1).max().unwrap() + 2).min(raster.height as i32 - 1);
    if max_x < 0 || max_y < 0 || min_x > max_x as usize || min_y > max_y as usize {
        return 0.0;
    }
    let mut total = 0_usize;
    let mut extra = 0_usize;
    for y in min_y..=max_y as usize {
        for x in min_x..=max_x as usize {
            let index = y * raster.width + x;
            if raster.edges[index] {
                total += 1;
                extra += usize::from(!covered[index]);
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        extra as f64 / total as f64
    }
}
fn observe(
    kind: MatchingCheckpoint,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MatchingCheckpoint),
) -> bool {
    hook(kind);
    cancellation.is_some_and(CancellationObserver::is_cancelled)
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
