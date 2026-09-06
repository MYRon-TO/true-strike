//! Deterministic ROI-to-edge preprocessing and shape-template extraction.

use std::collections::VecDeque;

use crate::domain::frame::Frame;
use crate::inspection::cancellation::CancellationObserver;
use crate::scheme::operators::color_mean_match::NormalizedRoi;

use super::template::{
    EdgePoint, MAX_CANONICAL_HEIGHT, MAX_CANONICAL_WIDTH, MAX_EDGE_POINTS, MAX_TEMPLATE_PIXELS,
    MIN_EDGE_POINTS, ShapeTemplate, TemplateError,
};

pub const RECOMMENDED_LOW_THRESHOLD: u16 = 112;
pub const RECOMMENDED_HIGH_THRESHOLD: u16 = 224;
pub const MAX_GRADIENT_THRESHOLD: u16 = 2040;
pub const EDGE_GUARD_PX: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EdgeThresholds {
    pub low: u16,
    pub high: u16,
}

/// Validates the frame-independent logical extraction inputs in protocol order.
pub fn validate_extraction_inputs(
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
) -> Result<(), ExtractionError> {
    let right = roi.x + roi.width;
    let bottom = roi.y + roi.height;
    if ![roi.x, roi.y, roi.width, roi.height, right, bottom]
        .into_iter()
        .all(f64::is_finite)
        || roi.x < 0.0
        || roi.y < 0.0
        || roi.width <= 0.0
        || roi.height <= 0.0
        || right > 1.0
        || bottom > 1.0
    {
        return Err(ExtractionError::InvalidRoiEdge);
    }
    if thresholds.low == 0
        || thresholds.low > thresholds.high
        || thresholds.high > MAX_GRADIENT_THRESHOLD
    {
        return Err(ExtractionError::InvalidThresholds);
    }
    Ok(())
}

/// Returns the exact pixel bounds used by production ROI preprocessing.
pub fn rasterized_roi_bounds(
    frame: &Frame,
    roi: NormalizedRoi,
) -> Result<(u32, u32, u32, u32), ExtractionError> {
    let image_width = u64::from(frame.image().width().get());
    let image_height = u64::from(frame.image().height().get());
    let left = raster_edge(roi.x, image_width, f64::floor)?;
    let top = raster_edge(roi.y, image_height, f64::floor)?;
    let right = raster_edge(roi.x + roi.width, image_width, f64::ceil)?;
    let bottom = raster_edge(roi.y + roi.height, image_height, f64::ceil)?;
    if left >= right || top >= bottom {
        return Err(ExtractionError::EmptyRasterizedRoi);
    }
    Ok((
        u32::try_from(left).map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
        u32::try_from(top).map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
        u32::try_from(right).map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
        u32::try_from(bottom).map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
    ))
}

impl Default for EdgeThresholds {
    fn default() -> Self {
        Self {
            low: RECOMMENDED_LOW_THRESHOLD,
            high: RECOMMENDED_HIGH_THRESHOLD,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtractionError {
    InvalidThresholds,
    InvalidRoiEdge,
    RoiEdgeOutOfBounds,
    EmptyRasterizedRoi,
    DimensionsExceeded,
    ArithmeticOverflow,
    CoordinateOutOfBounds,
    NoEdges,
    TooFewEdges,
    TooManyEdges,
    Template(TemplateError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShapeTemplateBounds {
    pub min_x: u16,
    pub min_y: u16,
    pub max_x: u16,
    pub max_y: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeExtraction {
    pub template: ShapeTemplate,
    pub template_bounds: ShapeTemplateBounds,
    pub edge_count: usize,
    pub edge_density: f64,
    pub raw_edge_count: usize,
    pub border_filtered_edge_count: usize,
    pub border_filtered_edge_ratio: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExtractionOutcome {
    Completed(ShapeExtraction),
    Failed(ExtractionError),
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RasterizedEdges {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) edges: Vec<bool>,
    pub(crate) raw_edge_count: usize,
    pub(crate) border_filtered_edge_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PreprocessCheckpoint {
    RoiRows,
    HorizontalSmoothRows,
    VerticalSmoothRows,
    SobelNmsRows,
    HysteresisQueue,
    BeforeTemplate,
}

pub fn extract_shape_template(
    frame: &Frame,
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
) -> ExtractionOutcome {
    extract_shape_template_with_hook(frame, roi, thresholds, cancellation, &mut |_| {})
}

pub(crate) fn extract_shape_template_with_hook(
    frame: &Frame,
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> ExtractionOutcome {
    match extract(frame, roi, thresholds, cancellation, hook) {
        Ok(Some(template)) => ExtractionOutcome::Completed(template),
        Ok(None) => ExtractionOutcome::Cancelled,
        Err(error) => ExtractionOutcome::Failed(error),
    }
}

fn extract(
    frame: &Frame,
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> Result<Option<ShapeExtraction>, ExtractionError> {
    let Some(raster) = preprocess_edges(frame, roi, thresholds, cancellation, hook)? else {
        return Ok(None);
    };
    let points = edge_points(&raster.edges, raster.width, raster.height)?;
    hook(PreprocessCheckpoint::BeforeTemplate);
    if cancelled(cancellation) {
        return Ok(None);
    }
    let edge_count = points.len();
    let template_bounds = ShapeTemplateBounds {
        min_x: points.iter().map(|point| point.x).min().expect("nonempty"),
        min_y: points.iter().map(|point| point.y).min().expect("nonempty"),
        max_x: points.iter().map(|point| point.x).max().expect("nonempty"),
        max_y: points.last().expect("validated nonempty edges").y,
    };
    let pixel_count = raster
        .width
        .checked_mul(raster.height)
        .ok_or(ExtractionError::ArithmeticOverflow)?;
    let template = ShapeTemplate::new(raster.width as u16, raster.height as u16, points)
        .map_err(ExtractionError::Template)?;
    Ok(Some(ShapeExtraction {
        template,
        template_bounds,
        edge_count,
        edge_density: edge_count as f64 / pixel_count as f64,
        raw_edge_count: raster.raw_edge_count,
        border_filtered_edge_count: raster.border_filtered_edge_count,
        border_filtered_edge_ratio: if raster.raw_edge_count == 0 {
            0.0
        } else {
            raster.border_filtered_edge_count as f64 / raster.raw_edge_count as f64
        },
    }))
}

pub(crate) fn preprocess_edges(
    frame: &Frame,
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> Result<Option<RasterizedEdges>, ExtractionError> {
    validate_extraction_inputs(roi, thresholds)?;
    let image = frame.image();
    let (left, top, right, bottom) = rasterized_roi_bounds(frame, roi)?;
    let left = u64::from(left);
    let top = u64::from(top);
    let right = u64::from(right);
    let bottom = u64::from(bottom);
    let width_u64 = right
        .checked_sub(left)
        .ok_or(ExtractionError::ArithmeticOverflow)?;
    let height_u64 = bottom
        .checked_sub(top)
        .ok_or(ExtractionError::ArithmeticOverflow)?;
    if width_u64 > u64::from(MAX_CANONICAL_WIDTH) || height_u64 > u64::from(MAX_CANONICAL_HEIGHT) {
        return Err(ExtractionError::DimensionsExceeded);
    }
    let width = usize::try_from(width_u64).map_err(|_| ExtractionError::ArithmeticOverflow)?;
    let height = usize::try_from(height_u64).map_err(|_| ExtractionError::ArithmeticOverflow)?;
    let len = checked_len(width, height)?;
    let mut gray = vec![0_u8; len];
    for y in 0..height {
        if !row_checkpoint(y, PreprocessCheckpoint::RoiRows, cancellation, hook) {
            return Ok(None);
        }
        for x in 0..width {
            let pixel = image
                .pixel(
                    u32::try_from(left + x as u64)
                        .map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
                    u32::try_from(top + y as u64)
                        .map_err(|_| ExtractionError::CoordinateOutOfBounds)?,
                )
                .ok_or(ExtractionError::CoordinateOutOfBounds)?;
            gray[y * width + x] = bt601_gray(pixel);
        }
    }
    let Some(smooth) = smooth(&gray, width, height, cancellation, hook)? else {
        return Ok(None);
    };
    let Some(nms) = sobel_nms(&smooth, width, height, cancellation, hook)? else {
        return Ok(None);
    };
    let Some(mut edges) = hysteresis(&nms, width, height, thresholds, cancellation, hook)? else {
        return Ok(None);
    };
    let (raw_edge_count, border_filtered_edge_count) =
        filter_boundary_edges(&mut edges, width, height);
    Ok(Some(RasterizedEdges {
        width,
        height,
        edges,
        raw_edge_count,
        border_filtered_edge_count,
    }))
}

fn edge_points(
    edges: &[bool],
    width: usize,
    _height: usize,
) -> Result<Vec<EdgePoint>, ExtractionError> {
    let edge_count = edges.iter().filter(|&&edge| edge).count();
    if edge_count == 0 {
        return Err(ExtractionError::NoEdges);
    }
    if edge_count > MAX_EDGE_POINTS {
        return Err(ExtractionError::TooManyEdges);
    }
    let mut points = Vec::with_capacity(edge_count);
    for (index, &edge) in edges.iter().enumerate() {
        if edge {
            let x = index % width;
            let y = index / width;
            points.push(EdgePoint {
                x: x as u16,
                y: y as u16,
            });
        }
    }
    if points.len() < MIN_EDGE_POINTS {
        return Err(ExtractionError::TooFewEdges);
    }
    Ok(points)
}

fn filter_boundary_edges(edges: &mut [bool], width: usize, height: usize) -> (usize, usize) {
    let mut raw_edge_count = 0;
    let mut border_filtered_edge_count = 0;
    for (index, edge) in edges.iter_mut().enumerate() {
        if !*edge {
            continue;
        }
        raw_edge_count += 1;
        let x = index % width;
        let y = index / width;
        if x < EDGE_GUARD_PX
            || y < EDGE_GUARD_PX
            || x >= width.saturating_sub(EDGE_GUARD_PX)
            || y >= height.saturating_sub(EDGE_GUARD_PX)
        {
            *edge = false;
            border_filtered_edge_count += 1;
        }
    }
    (raw_edge_count, border_filtered_edge_count)
}

fn checked_len(width: usize, height: usize) -> Result<usize, ExtractionError> {
    width
        .checked_mul(height)
        .filter(|&len| len > 0 && len <= MAX_TEMPLATE_PIXELS)
        .ok_or(ExtractionError::ArithmeticOverflow)
}

fn bt601_gray(pixel: [u8; 3]) -> u8 {
    ((77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]) + 128) >> 8)
        as u8
}

fn raster_edge(
    value: f64,
    dimension: u64,
    rounding: fn(f64) -> f64,
) -> Result<u64, ExtractionError> {
    let scaled = value * dimension as f64;
    if !scaled.is_finite() || scaled < 0.0 {
        return Err(ExtractionError::InvalidRoiEdge);
    }
    let rounded = rounding(scaled);
    if rounded > dimension as f64 {
        return Err(ExtractionError::RoiEdgeOutOfBounds);
    }
    Ok(rounded as u64)
}

fn smooth(
    input: &[u8],
    width: usize,
    height: usize,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> Result<Option<Vec<u8>>, ExtractionError> {
    const K: [u16; 5] = [1, 4, 6, 4, 1];
    let len = checked_len(width, height)?;
    let mut horizontal = vec![0_u8; len];
    for y in 0..height {
        if !row_checkpoint(
            y,
            PreprocessCheckpoint::HorizontalSmoothRows,
            cancellation,
            hook,
        ) {
            return Ok(None);
        }
        for x in 0..width {
            let sum: u16 = K
                .iter()
                .enumerate()
                .map(|(k, &weight)| {
                    weight * u16::from(input[y * width + clamp_offset(x, k, width)])
                })
                .sum();
            horizontal[y * width + x] = ((sum + 8) >> 4) as u8;
        }
    }
    let mut output = vec![0_u8; len];
    for y in 0..height {
        if !row_checkpoint(
            y,
            PreprocessCheckpoint::VerticalSmoothRows,
            cancellation,
            hook,
        ) {
            return Ok(None);
        }
        for x in 0..width {
            let sum: u16 = K
                .iter()
                .enumerate()
                .map(|(k, &weight)| {
                    weight * u16::from(horizontal[clamp_offset(y, k, height) * width + x])
                })
                .sum();
            output[y * width + x] = ((sum + 8) >> 4) as u8;
        }
    }
    Ok((!cancelled(cancellation)).then_some(output))
}

fn clamp_offset(center: usize, kernel_index: usize, limit: usize) -> usize {
    center
        .saturating_add(kernel_index)
        .saturating_sub(2)
        .min(limit - 1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Direction {
    Horizontal,
    Vertical,
    DownRight,
    DownLeft,
}

fn quantize(gx: i16, gy: i16) -> Direction {
    let ax = gx.unsigned_abs();
    let ay = gy.unsigned_abs();
    if ay.saturating_mul(2) <= ax {
        Direction::Horizontal
    } else if ax.saturating_mul(2) <= ay {
        Direction::Vertical
    } else if (gx < 0) == (gy < 0) {
        Direction::DownRight
    } else {
        Direction::DownLeft
    }
}

fn sobel_nms(
    input: &[u8],
    width: usize,
    height: usize,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> Result<Option<Vec<u16>>, ExtractionError> {
    let len = checked_len(width, height)?;
    let mut magnitude = vec![0_u16; len];
    let mut direction = vec![Direction::Horizontal; len];
    for y in 0..height {
        if !row_checkpoint(y, PreprocessCheckpoint::SobelNmsRows, cancellation, hook) {
            return Ok(None);
        }
        for x in 0..width {
            let p = |dx: isize, dy: isize| {
                let px = x.saturating_add_signed(dx).min(width - 1);
                let py = y.saturating_add_signed(dy).min(height - 1);
                i16::from(input[py * width + px])
            };
            let gx = -p(-1, -1) + p(1, -1) - 2 * p(-1, 0) + 2 * p(1, 0) - p(-1, 1) + p(1, 1);
            let gy = -p(-1, -1) - 2 * p(0, -1) - p(1, -1) + p(-1, 1) + 2 * p(0, 1) + p(1, 1);
            let index = y * width + x;
            magnitude[index] = gx.unsigned_abs() + gy.unsigned_abs();
            direction[index] = quantize(gx, gy);
        }
    }
    let mut output = vec![0_u16; len];
    for y in 0..height {
        if !row_checkpoint(y, PreprocessCheckpoint::SobelNmsRows, cancellation, hook) {
            return Ok(None);
        }
        for x in 0..width {
            let neighbor = |dx: isize, dy: isize| {
                let nx = x.saturating_add_signed(dx).min(width - 1);
                let ny = y.saturating_add_signed(dy).min(height - 1);
                magnitude[ny * width + nx]
            };
            let (a, b) = match direction[y * width + x] {
                Direction::Horizontal => (neighbor(-1, 0), neighbor(1, 0)),
                Direction::Vertical => (neighbor(0, -1), neighbor(0, 1)),
                Direction::DownRight => (neighbor(-1, -1), neighbor(1, 1)),
                Direction::DownLeft => (neighbor(1, -1), neighbor(-1, 1)),
            };
            let value = magnitude[y * width + x];
            if value >= a && value >= b {
                output[y * width + x] = value;
            }
        }
    }
    Ok((!cancelled(cancellation)).then_some(output))
}

fn hysteresis(
    nms: &[u16],
    width: usize,
    height: usize,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> Result<Option<Vec<bool>>, ExtractionError> {
    let len = checked_len(width, height)?;
    let mut edges = vec![false; len];
    let mut queue = VecDeque::new();
    for (index, &value) in nms.iter().enumerate() {
        if value >= thresholds.high {
            edges[index] = true;
            queue.push_back(index);
        }
    }
    const NEIGHBORS: [(isize, isize); 8] = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ];
    let mut processed = 0_usize;
    while let Some(index) = queue.pop_front() {
        if processed.is_multiple_of(1024) {
            hook(PreprocessCheckpoint::HysteresisQueue);
            if cancelled(cancellation) {
                return Ok(None);
            }
        }
        processed += 1;
        let x = index % width;
        let y = index / width;
        for (dx, dy) in NEIGHBORS {
            let Some(nx) = x.checked_add_signed(dx).filter(|&v| v < width) else {
                continue;
            };
            let Some(ny) = y.checked_add_signed(dy).filter(|&v| v < height) else {
                continue;
            };
            let next = ny * width + nx;
            if !edges[next] && nms[next] >= thresholds.low {
                edges[next] = true;
                queue.push_back(next);
            }
        }
    }
    Ok(Some(edges))
}

fn row_checkpoint(
    row: usize,
    checkpoint: PreprocessCheckpoint,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(PreprocessCheckpoint),
) -> bool {
    if row.is_multiple_of(32) {
        hook(checkpoint);
        if cancelled(cancellation) {
            return false;
        }
    }
    true
}

fn cancelled(cancellation: Option<&CancellationObserver>) -> bool {
    cancellation.is_some_and(CancellationObserver::is_cancelled)
}

#[cfg(test)]
#[path = "preprocess_tests.rs"]
mod tests;
