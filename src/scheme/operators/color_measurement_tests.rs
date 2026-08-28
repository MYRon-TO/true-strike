use super::*;
use crate::domain::{
    frame::{Frame, Rgb8Image},
    id::FrameIdGenerator,
    time::UtcTimestamp,
};
use crate::inspection::cancellation::CancellationTrigger;

fn frame(width: u32, height: u32, pixels: Vec<u8>) -> Frame {
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

fn completed(frame: &Frame, roi: NormalizedRoi) -> RoiColorMeasurement {
    let ColorMeasurementOutcome::Completed(measurement) = measure_roi_color(frame, roi, None)
    else {
        panic!("measurement should complete")
    };
    measurement
}

fn full_roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    }
}

#[test]
fn rgb8_reference_colors_use_stable_hsv_conversion() {
    for (rgb, expected) in [
        ([0, 0, 0], [0.0, 0.0, 0.0]),
        ([255, 255, 255], [0.0, 0.0, 1.0]),
        ([128, 128, 128], [0.0, 0.0, 128.0 / 255.0]),
        ([255, 0, 0], [0.0, 1.0, 1.0]),
        ([0, 255, 0], [120.0, 1.0, 1.0]),
        ([0, 0, 255], [240.0, 1.0, 1.0]),
        ([128, 64, 32], [20.0, 0.75, 128.0 / 255.0]),
    ] {
        let measurement = completed(&frame(1, 1, rgb.to_vec()), full_roi());
        assert_eq!(
            [
                measurement.mean_h_deg,
                measurement.mean_s,
                measurement.mean_v
            ],
            expected
        );
        assert_eq!(measurement.pixel_count, 1);
    }
}

#[test]
fn single_full_edge_and_fractional_rois_keep_floor_ceil_rasterization() {
    let image = frame(4, 4, (0_u8..48).collect());
    for (roi, expected_count) in [
        (full_roi(), 16),
        (
            NormalizedRoi {
                x: 0.75,
                y: 0.25,
                width: 0.25,
                height: 0.5,
            },
            2,
        ),
        (
            NormalizedRoi {
                x: 0.26,
                y: 0.26,
                width: 0.01,
                height: 0.01,
            },
            1,
        ),
        (
            NormalizedRoi {
                x: 0.1,
                y: 0.1,
                width: 0.3,
                height: 0.3,
            },
            4,
        ),
    ] {
        assert_eq!(completed(&image, roi).pixel_count, expected_count);
    }
}

#[test]
fn cancellation_is_observed_before_pixels_after_each_row_and_after_means() {
    let image = frame(3, 2, vec![127; 18]);
    for checkpoint in [
        MeasurementCheckpoint::BeforeFirstPixel,
        MeasurementCheckpoint::FirstRowInProgress,
        MeasurementCheckpoint::MaximumRowWindow,
        MeasurementCheckpoint::AfterRgbMeans,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let mut reached = false;
        let outcome =
            measure_roi_color_with_hook(&image, full_roi(), Some(&observer), &mut |seen| {
                if seen == checkpoint {
                    reached = true;
                    trigger.cancel();
                }
            });
        assert!(reached);
        assert_eq!(outcome, ColorMeasurementOutcome::Cancelled);
    }
}

#[test]
fn no_cancellation_path_is_deterministic_and_invalid_roi_returns_closed_error() {
    let image = frame(2, 1, vec![255, 0, 0, 0, 0, 255]);
    let first = measure_roi_color(&image, full_roi(), None);
    assert_eq!(first, measure_roi_color(&image, full_roi(), None));
    assert_eq!(
        measure_roi_color(
            &image,
            NormalizedRoi {
                x: 1.0,
                y: 0.0,
                width: 0.0,
                height: 1.0,
            },
            None,
        ),
        ColorMeasurementOutcome::Failed(ColorMeasurementError::EmptyRasterizedRoi)
    );
}
