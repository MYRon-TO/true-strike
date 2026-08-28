//! Pure, deterministic ROI color measurement shared by color operators and extraction.

use crate::domain::frame::Frame;
use crate::inspection::cancellation::CancellationObserver;

use super::color_mean_match::NormalizedRoi;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoiColorMeasurement {
    pub mean_r: f64,
    pub mean_g: f64,
    pub mean_b: f64,
    pub mean_h_deg: f64,
    pub mean_s: f64,
    pub mean_v: f64,
    pub pixel_count: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorMeasurementError {
    InvalidRoiEdge,
    RoiEdgeOutOfBounds,
    EmptyRasterizedRoi,
    ArithmeticOverflow,
    CoordinateOutOfBounds,
    PixelCountExceedsI64,
    NonFiniteResult,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorMeasurementOutcome {
    Completed(RoiColorMeasurement),
    Cancelled,
    Failed(ColorMeasurementError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeasurementCheckpoint {
    BeforeFirstPixel,
    FirstRowInProgress,
    MaximumRowWindow,
    AfterRgbMeans,
}

pub fn measure_roi_color(
    frame: &Frame,
    roi: NormalizedRoi,
    cancellation: Option<&CancellationObserver>,
) -> ColorMeasurementOutcome {
    measure_roi_color_with_hook(frame, roi, cancellation, &mut |_| {})
}

pub(crate) fn measure_roi_color_with_hook(
    frame: &Frame,
    roi: NormalizedRoi,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MeasurementCheckpoint),
) -> ColorMeasurementOutcome {
    match measure(frame, roi, cancellation, hook) {
        Ok(Some(measurement)) => ColorMeasurementOutcome::Completed(measurement),
        Ok(None) => ColorMeasurementOutcome::Cancelled,
        Err(error) => ColorMeasurementOutcome::Failed(error),
    }
}

fn measure(
    frame: &Frame,
    roi: NormalizedRoi,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(MeasurementCheckpoint),
) -> Result<Option<RoiColorMeasurement>, ColorMeasurementError> {
    let image = frame.image();
    let width = u64::from(image.width().get());
    let height = u64::from(image.height().get());
    let left = raster_edge(roi.x, width, f64::floor)?;
    let top = raster_edge(roi.y, height, f64::floor)?;
    let right = raster_edge(roi.x + roi.width, width, f64::ceil)?;
    let bottom = raster_edge(roi.y + roi.height, height, f64::ceil)?;
    if left >= right || right > width || top >= bottom || bottom > height {
        return Err(ColorMeasurementError::EmptyRasterizedRoi);
    }
    let roi_width = right
        .checked_sub(left)
        .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
    let roi_height = bottom
        .checked_sub(top)
        .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
    let pixel_count = roi_width
        .checked_mul(roi_height)
        .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
    if pixel_count == 0 {
        return Err(ColorMeasurementError::EmptyRasterizedRoi);
    }

    hook(MeasurementCheckpoint::BeforeFirstPixel);
    if is_cancelled(cancellation) {
        return Ok(None);
    }
    let mut sum_r = 0_u64;
    let mut sum_g = 0_u64;
    let mut sum_b = 0_u64;
    for y in top..bottom {
        for x in left..right {
            let pixel = image
                .pixel(
                    u32::try_from(x).map_err(|_| ColorMeasurementError::CoordinateOutOfBounds)?,
                    u32::try_from(y).map_err(|_| ColorMeasurementError::CoordinateOutOfBounds)?,
                )
                .ok_or(ColorMeasurementError::CoordinateOutOfBounds)?;
            sum_r = sum_r
                .checked_add(u64::from(pixel[0]))
                .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
            sum_g = sum_g
                .checked_add(u64::from(pixel[1]))
                .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
            sum_b = sum_b
                .checked_add(u64::from(pixel[2]))
                .ok_or(ColorMeasurementError::ArithmeticOverflow)?;
            if y == top && x == left {
                hook(MeasurementCheckpoint::FirstRowInProgress);
            }
            if y == bottom - 1 && x == left {
                hook(MeasurementCheckpoint::MaximumRowWindow);
            }
        }
        if is_cancelled(cancellation) {
            return Ok(None);
        }
    }

    let denominator = (pixel_count as f64) * 255.0;
    if !denominator.is_finite() || denominator <= 0.0 {
        return Err(ColorMeasurementError::NonFiniteResult);
    }
    let mean_r = sum_r as f64 / denominator;
    let mean_g = sum_g as f64 / denominator;
    let mean_b = sum_b as f64 / denominator;
    hook(MeasurementCheckpoint::AfterRgbMeans);
    if is_cancelled(cancellation) {
        return Ok(None);
    }

    let c_max = mean_r.max(mean_g).max(mean_b);
    let c_min = mean_r.min(mean_g).min(mean_b);
    let delta = c_max - c_min;
    let mean_v = c_max;
    let mean_s = if c_max == 0.0 { 0.0 } else { delta / c_max };
    let mean_h_deg = if delta == 0.0 {
        0.0
    } else if c_max == mean_r {
        60.0 * ((mean_g - mean_b) / delta).rem_euclid(6.0)
    } else if c_max == mean_g {
        60.0 * (((mean_b - mean_r) / delta) + 2.0)
    } else {
        60.0 * (((mean_r - mean_g) / delta) + 4.0)
    };
    if [mean_r, mean_g, mean_b, mean_h_deg, mean_s, mean_v]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(ColorMeasurementError::NonFiniteResult);
    }
    let pixel_count =
        i64::try_from(pixel_count).map_err(|_| ColorMeasurementError::PixelCountExceedsI64)?;
    Ok(Some(RoiColorMeasurement {
        mean_r,
        mean_g,
        mean_b,
        mean_h_deg,
        mean_s,
        mean_v,
        pixel_count,
    }))
}

fn raster_edge(
    value: f64,
    dimension: u64,
    rounding: fn(f64) -> f64,
) -> Result<u64, ColorMeasurementError> {
    let scaled = value * dimension as f64;
    if !scaled.is_finite() || scaled < 0.0 {
        return Err(ColorMeasurementError::InvalidRoiEdge);
    }
    let rounded = rounding(scaled);
    if rounded > dimension as f64 {
        return Err(ColorMeasurementError::RoiEdgeOutOfBounds);
    }
    Ok(rounded as u64)
}

fn is_cancelled(cancellation: Option<&CancellationObserver>) -> bool {
    cancellation.is_some_and(CancellationObserver::is_cancelled)
}

#[cfg(test)]
#[path = "color_measurement_tests.rs"]
mod tests;
