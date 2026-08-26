use super::*;
use crate::domain::{
    frame::{Frame, Rgb8Image},
    id::{FrameIdGenerator, StageId},
    time::UtcTimestamp,
};
use crate::inspection::{
    cancellation::CancellationTrigger,
    operator::{ArtifactProvider, OperatorExecutionContext},
    result::StageOutputValue,
};
use crate::scheme::operators::color_measurement::{ColorMeasurementOutcome, measure_roi_color};

struct NoArtifacts;
impl ArtifactProvider for NoArtifacts {}

fn parameters(
    target: HsvTarget,
    tolerance: HsvTolerance,
    roi: NormalizedRoi,
) -> ColorMeanMatchExecutable {
    ColorMeanMatchExecutable {
        parameters: ColorMeanMatchParameters {
            roi,
            target,
            tolerance,
        },
    }
}

fn frame(width: u32, height: u32, pixels: Vec<u8>) -> Frame {
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

fn execute(
    executable: &ColorMeanMatchExecutable,
    frame: &Frame,
    cancelled: bool,
) -> OperatorOutcome {
    let (trigger, observer) = CancellationTrigger::new();
    if cancelled {
        trigger.cancel();
    }
    let stage_id = StageId::new("color").unwrap();
    let mut artifacts = NoArtifacts;
    executable.execute(OperatorExecutionContext {
        stage_id: &stage_id,
        frame: Some(frame),
        prior_outputs: &[],
        artifacts: &mut artifacts,
        cancellation: &observer,
    })
}

fn float_field(outcome: &OperatorOutcome, name: &str) -> f64 {
    let OperatorOutcome::Completed { output, .. } = outcome else {
        panic!("completed outcome expected")
    };
    let StageOutputValue::Float64(value) = &output
        .fields
        .iter()
        .find(|field| field.field_id.as_str() == name)
        .unwrap()
        .value
    else {
        panic!("float field expected")
    };
    value.get()
}

#[test]
fn primary_colors_and_gray_follow_exact_hsv_branches() {
    for (rgb, expected) in [
        ([0, 0, 0], [0.0, 0.0, 0.0]),
        ([255, 255, 255], [0.0, 0.0, 1.0]),
        ([255, 0, 0], [0.0, 1.0, 1.0]),
        ([0, 255, 0], [120.0, 1.0, 1.0]),
        ([0, 0, 255], [240.0, 1.0, 1.0]),
        ([128, 128, 128], [0.0, 0.0, 128.0 / 255.0]),
    ] {
        let image = frame(1, 1, rgb.to_vec());
        let executable = parameters(
            HsvTarget {
                h_deg: expected[0],
                s: expected[1],
                v: expected[2],
            },
            HsvTolerance {
                h_deg: 0.0,
                s: 0.0,
                v: 0.0,
            },
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        );
        let outcome = execute(&executable, &image, false);
        assert_eq!(float_field(&outcome, "mean_h_deg"), expected[0]);
        assert_eq!(float_field(&outcome, "mean_s"), expected[1]);
        assert_eq!(float_field(&outcome, "mean_v"), expected[2]);
        let OperatorOutcome::Completed { output, .. } = outcome else {
            unreachable!()
        };
        assert_eq!(output.fields[0].value, StageOutputValue::Bool(true));
    }
}

#[test]
fn operator_fields_are_identical_to_shared_measurement() {
    let image = frame(2, 2, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 128, 64, 32]);
    let roi = NormalizedRoi {
        x: 0.2,
        y: 0.2,
        width: 0.6,
        height: 0.6,
    };
    let ColorMeasurementOutcome::Completed(measurement) = measure_roi_color(&image, roi, None)
    else {
        panic!("shared measurement should complete")
    };
    let outcome = execute(
        &parameters(
            HsvTarget {
                h_deg: 0.0,
                s: 0.0,
                v: 0.0,
            },
            HsvTolerance {
                h_deg: 180.0,
                s: 1.0,
                v: 1.0,
            },
            roi,
        ),
        &image,
        false,
    );
    assert_eq!(float_field(&outcome, "mean_r"), measurement.mean_r);
    assert_eq!(float_field(&outcome, "mean_g"), measurement.mean_g);
    assert_eq!(float_field(&outcome, "mean_b"), measurement.mean_b);
    assert_eq!(float_field(&outcome, "mean_h_deg"), measurement.mean_h_deg);
    assert_eq!(float_field(&outcome, "mean_s"), measurement.mean_s);
    assert_eq!(float_field(&outcome, "mean_v"), measurement.mean_v);
    let OperatorOutcome::Completed { output, .. } = outcome else {
        unreachable!()
    };
    assert_eq!(
        output.fields[10].value,
        StageOutputValue::Int64(measurement.pixel_count)
    );
}

#[test]
fn roi_rounding_output_order_units_and_inclusive_circular_tolerance_are_stable() {
    let image = frame(
        3,
        2,
        vec![
            255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255,
        ],
    );
    let executable = parameters(
        HsvTarget {
            h_deg: 359.0,
            s: 1.0,
            v: 1.0,
        },
        HsvTolerance {
            h_deg: 1.0,
            s: 0.0,
            v: 0.0,
        },
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 0.2,
            height: 0.4,
        },
    );
    let first = execute(&executable, &image, false);
    let second = execute(&executable, &image, false);
    assert_eq!(first, second);
    let OperatorOutcome::Completed {
        output,
        measurements,
        defects,
        visualization,
    } = first
    else {
        unreachable!()
    };
    assert_eq!(output.fields.len(), 11);
    assert_eq!(
        measurements
            .iter()
            .map(|m| m.field_id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "mean_r",
            "mean_g",
            "mean_b",
            "mean_h_deg",
            "mean_s",
            "mean_v",
            "delta_h_deg",
            "delta_s",
            "delta_v",
            "pixel_count"
        ]
    );
    assert_eq!(measurements[3].unit, MeasurementUnit::Degrees);
    assert_eq!(measurements[9].unit, MeasurementUnit::Pixels);
    assert!(measurements.iter().all(|m| m.stage_id.as_str() == "color"));
    assert!(defects.is_empty());
    assert_eq!(visualization, Visualization::None);
    assert_eq!(output.fields[0].value, StageOutputValue::Bool(true));
    assert_eq!(output.fields[10].value, StageOutputValue::Int64(1));
}

#[test]
fn low_saturation_still_compares_hue_and_cancellation_publishes_nothing() {
    let image = frame(1, 1, vec![128, 128, 128]);
    let executable = parameters(
        HsvTarget {
            h_deg: 180.0,
            s: 0.0,
            v: 128.0 / 255.0,
        },
        HsvTolerance {
            h_deg: 179.0,
            s: 0.0,
            v: 0.0,
        },
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
    );
    let outcome = execute(&executable, &image, false);
    let OperatorOutcome::Completed { output, .. } = outcome else {
        unreachable!()
    };
    assert_eq!(output.fields[0].value, StageOutputValue::Bool(false));
    assert_eq!(
        execute(&executable, &image, true),
        OperatorOutcome::Cancelled
    );
}

#[test]
fn full_frame_and_each_edge_roi_rasterize_to_nonempty_in_bounds_regions() {
    let image = frame(4, 4, vec![0; 4 * 4 * 3]);
    for (roi, expected_count) in [
        (
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            16,
        ),
        (
            NormalizedRoi {
                x: 0.0,
                y: 0.25,
                width: 0.25,
                height: 0.5,
            },
            2,
        ),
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
                x: 0.25,
                y: 0.0,
                width: 0.5,
                height: 0.25,
            },
            2,
        ),
        (
            NormalizedRoi {
                x: 0.25,
                y: 0.75,
                width: 0.5,
                height: 0.25,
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
    ] {
        let executable = parameters(
            HsvTarget {
                h_deg: 0.0,
                s: 0.0,
                v: 0.0,
            },
            HsvTolerance {
                h_deg: 0.0,
                s: 0.0,
                v: 0.0,
            },
            roi,
        );
        let OperatorOutcome::Completed { output, .. } = execute(&executable, &image, false) else {
            unreachable!()
        };
        assert_eq!(
            output.fields[10].value,
            StageOutputValue::Int64(expected_count)
        );
    }
}

#[test]
fn qualification_injection_points_cancel_through_production_checkpoints() {
    let image = frame(4, 3, vec![127; 4 * 3 * 3]);
    let executable = parameters(
        HsvTarget {
            h_deg: 0.0,
            s: 0.0,
            v: 0.5,
        },
        HsvTolerance {
            h_deg: 180.0,
            s: 1.0,
            v: 1.0,
        },
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
    );
    for point in [
        QualificationCheckpoint::BeforeFirstPixel,
        QualificationCheckpoint::FirstRowInProgress,
        QualificationCheckpoint::MaximumRowWindow,
        QualificationCheckpoint::AfterRgbMeans,
        QualificationCheckpoint::BeforeStageOutput,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let stage_id = StageId::new("qualification").unwrap();
        let mut artifacts = NoArtifacts;
        let mut reached = false;
        let outcome = executable.execute_for_qualification(
            OperatorExecutionContext {
                stage_id: &stage_id,
                frame: Some(&image),
                prior_outputs: &[],
                artifacts: &mut artifacts,
                cancellation: &observer,
            },
            &mut |seen| {
                if seen == point {
                    reached = true;
                    trigger.cancel();
                }
            },
        );
        assert!(reached);
        assert_eq!(outcome, OperatorOutcome::Cancelled);
    }
}
