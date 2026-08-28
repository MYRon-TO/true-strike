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

fn frame(rgb: [u8; 3]) -> Frame {
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, rgb.to_vec()).unwrap(),
    )
}

fn outcome(target: HsvTarget, tolerance: HsvTolerance, rgb: [u8; 3]) -> OperatorOutcome {
    let executable = ColorMeanMatchExecutable::for_qualification(ColorMeanMatchParameters {
        roi: NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        target,
        tolerance,
    });
    let image = frame(rgb);
    let (_, cancellation) = CancellationTrigger::new();
    let stage_id = StageId::new("color").unwrap();
    let mut artifacts = NoArtifacts;
    executable.execute(OperatorExecutionContext {
        stage_id: &stage_id,
        frame: Some(&image),
        prior_outputs: &[],
        artifacts: &mut artifacts,
        cancellation: &cancellation,
    })
}

fn matched(outcome: &OperatorOutcome) -> bool {
    let OperatorOutcome::Completed { output, .. } = outcome else {
        panic!("completed outcome expected")
    };
    let StageOutputValue::Bool(value) = output.fields[0].value else {
        panic!("matched field expected")
    };
    value
}

#[test]
fn target_thresholds_are_inclusive_and_target_only() {
    let epsilon = 1.0e-12;
    for (target, expected) in [
        (
            HsvTarget {
                h_deg: 0.0,
                s: 1.0,
                v: BLACK_V_THRESHOLD - epsilon,
            },
            true,
        ),
        (
            HsvTarget {
                h_deg: 0.0,
                s: 1.0,
                v: BLACK_V_THRESHOLD,
            },
            true,
        ),
        (
            HsvTarget {
                h_deg: 0.0,
                s: 1.0,
                v: BLACK_V_THRESHOLD + epsilon,
            },
            false,
        ),
        (
            HsvTarget {
                h_deg: 0.0,
                s: ACHROMATIC_S_THRESHOLD - epsilon,
                v: 1.0,
            },
            true,
        ),
        (
            HsvTarget {
                h_deg: 0.0,
                s: ACHROMATIC_S_THRESHOLD,
                v: 1.0,
            },
            true,
        ),
        (
            HsvTarget {
                h_deg: 0.0,
                s: ACHROMATIC_S_THRESHOLD + epsilon,
                v: 1.0,
            },
            false,
        ),
    ] {
        assert_eq!(target_ignores_hue(target), expected, "target={target:?}");
    }
}

#[test]
fn approved_rgb_samples_have_the_expected_classification() {
    for (rgb, expected) in [
        ([0, 0, 0], true),
        ([8, 8, 8], true),
        ([20, 20, 20], true),
        ([255, 255, 255], true),
        ([128, 128, 128], true),
        ([128, 124, 124], true),
        ([255, 0, 0], false),
        ([0, 255, 0], false),
        ([0, 0, 255], false),
        ([128, 102, 102], false),
    ] {
        let ColorMeasurementOutcome::Completed(measurement) = measure_roi_color(
            &frame(rgb),
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            None,
        ) else {
            panic!("measurement should complete")
        };
        assert_eq!(
            target_ignores_hue(HsvTarget {
                h_deg: measurement.mean_h_deg,
                s: measurement.mean_s,
                v: measurement.mean_v,
            }),
            expected,
            "rgb={rgb:?}"
        );
    }
}

#[test]
fn ignored_hue_skips_only_hue_condition_and_keeps_hue_outputs() {
    let target = HsvTarget {
        h_deg: 180.0,
        s: 0.0,
        v: 128.0 / 255.0,
    };
    let accepted = outcome(
        target,
        HsvTolerance {
            h_deg: 0.0,
            s: 0.0,
            v: 0.0,
        },
        [128, 128, 128],
    );
    assert!(matched(&accepted));
    let OperatorOutcome::Completed { output, .. } = accepted else {
        unreachable!()
    };
    assert!(
        output
            .fields
            .iter()
            .any(|field| field.field_id.as_str() == "mean_h_deg")
    );
    let delta = output
        .fields
        .iter()
        .find(|field| field.field_id.as_str() == "delta_h_deg")
        .unwrap();
    assert_eq!(
        delta.value,
        StageOutputValue::Float64(crate::scheme::FiniteF64::new(180.0).unwrap())
    );

    assert!(!matched(&outcome(
        target,
        HsvTolerance {
            h_deg: 180.0,
            s: 0.0,
            v: 1.0
        },
        [129, 128, 128],
    )));
    assert!(!matched(&outcome(
        target,
        HsvTolerance {
            h_deg: 180.0,
            s: 1.0,
            v: 0.0
        },
        [129, 129, 129],
    )));
}

#[test]
fn chromatic_target_uses_shortest_circular_hue_distance() {
    assert!(matched(&outcome(
        HsvTarget {
            h_deg: 359.0,
            s: 1.0,
            v: 1.0
        },
        HsvTolerance {
            h_deg: 1.0,
            s: 0.0,
            v: 0.0
        },
        [255, 0, 0],
    )));
    assert!(!matched(&outcome(
        HsvTarget {
            h_deg: 358.0,
            s: 1.0,
            v: 1.0
        },
        HsvTolerance {
            h_deg: 1.0,
            s: 0.0,
            v: 0.0
        },
        [255, 0, 0],
    )));
}
