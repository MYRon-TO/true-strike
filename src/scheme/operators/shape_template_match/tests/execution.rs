use super::super::*;

use crate::domain::{
    frame::{Frame, Rgb8Image},
    id::{FrameIdGenerator, StageId},
    time::UtcTimestamp,
};
use crate::inspection::{
    cancellation::CancellationTrigger,
    operator::{ArtifactProvider, OperatorExecutionContext, OperatorOutcome},
    result::{
        MeasurementUnit, StageOutputValue, Visualization, VisualizationGeometry,
        VisualizationSemantic,
    },
};
use crate::scheme::FiniteF64;
use crate::shape::matching::{MatchResult, TransformedPoint};
use crate::shape::preprocess::{ExtractionOutcome, extract_shape_template};

struct NoArtifacts;
impl ArtifactProvider for NoArtifacts {}

fn f(value: f64) -> ParameterValue {
    ParameterValue::Float64(FiniteF64::new(value).unwrap())
}

fn frame(width: u32, height: u32, shift_x: i32, blank: bool) -> Frame {
    let mut pixels = vec![0; width as usize * height as usize * 3];
    if !blank {
        let left = 400_i32 + shift_x;
        let right = 800_i32 + shift_x;
        for y in 200..500_i32 {
            for x in left..right {
                if x >= 0 && x < width as i32 && y < height as i32 {
                    let offset = (y as usize * width as usize + x as usize) * 3;
                    pixels[offset..offset + 3].fill(255);
                }
            }
        }
    }
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

fn parameters(template: &ShapeTemplate) -> ParameterValue {
    ParameterValue::Object(vec![
        (
            "search_roi".into(),
            ParameterValue::Object(vec![
                ("x".into(), f(0.0)),
                ("y".into(), f(0.0)),
                ("width".into(), f(1.0)),
                ("height".into(), f(1.0)),
            ]),
        ),
        (
            "template".into(),
            super::super::encode_template_parameter(template).unwrap(),
        ),
        ("low_threshold".into(), ParameterValue::Int64(112)),
        ("high_threshold".into(), ParameterValue::Int64(224)),
        ("maximum_translation_x_px".into(), ParameterValue::Int64(15)),
        ("maximum_translation_y_px".into(), ParameterValue::Int64(15)),
        ("maximum_rotation_deg".into(), f(5.0)),
        ("maximum_match_distance".into(), f(3.0)),
        ("minimum_edge_coverage".into(), f(0.77)),
        ("maximum_missing_ratio".into(), f(0.23)),
    ])
}

fn executable_and_standard() -> (Arc<ShapeTemplateMatchExecutable>, Frame) {
    let standard = frame(1280, 720, 0, false);
    let ExtractionOutcome::Completed(extraction) = extract_shape_template(
        &standard,
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        EdgeThresholds::default(),
        None,
    ) else {
        panic!("deterministic standard frame must extract")
    };
    (build(&parameters(&extraction.template)), standard)
}

fn execute(
    executable: &ShapeTemplateMatchExecutable,
    frame: &Frame,
    cancelled: bool,
) -> OperatorOutcome {
    let (trigger, observer) = CancellationTrigger::new();
    if cancelled {
        trigger.cancel();
    }
    let stage_id = StageId::new("shape").unwrap();
    let mut artifacts = NoArtifacts;
    executable.execute(OperatorExecutionContext {
        stage_id: &stage_id,
        frame: Some(frame),
        prior_outputs: &[],
        artifacts: &mut artifacts,
        cancellation: &observer,
    })
}

fn assert_complete(outcome: &OperatorOutcome, expected_match: bool) {
    let OperatorOutcome::Completed {
        output,
        measurements,
        defects,
        visualization,
    } = outcome
    else {
        panic!("completed adapter outcome expected, got {outcome:?}")
    };
    assert_eq!(output.output_type.0, STAGE_OUTPUT_TYPE);
    assert_eq!(output.fields.len(), 7);
    assert_eq!(
        output.fields[0].value,
        StageOutputValue::Bool(expected_match)
    );
    assert_eq!(measurements.len(), 6);
    assert_eq!(
        measurements
            .iter()
            .map(|value| value.unit)
            .collect::<Vec<_>>(),
        [
            MeasurementUnit::Unitless,
            MeasurementUnit::Pixels,
            MeasurementUnit::Pixels,
            MeasurementUnit::Degrees,
            MeasurementUnit::Unitless,
            MeasurementUnit::Unitless,
        ]
    );
    assert!(defects.is_empty());
    let Visualization::Primitives(primitives) = visualization else {
        panic!("shape visualization primitives expected")
    };
    assert_eq!(primitives.len(), 4);
    assert_eq!(
        primitives
            .iter()
            .map(|primitive| primitive.semantic)
            .collect::<Vec<_>>(),
        [
            VisualizationSemantic::SearchRegion,
            VisualizationSemantic::ExpectedTemplate,
            VisualizationSemantic::BestMatch,
            VisualizationSemantic::MissingTemplate,
        ]
    );
    assert!(
        primitives
            .iter()
            .all(|primitive| primitive.source_stage_id.as_str() == "shape")
    );

    let VisualizationGeometry::PixelRect(search) = &primitives[0].geometry else {
        panic!("search region must be a rectangle")
    };
    assert_eq!(
        (
            search.x().get(),
            search.y().get(),
            search.width().get(),
            search.height().get()
        ),
        (0.0, 0.0, 1280.0, 720.0)
    );
    for primitive in &primitives[1..] {
        assert!(matches!(
            primitive.geometry,
            VisualizationGeometry::PixelPointSet(_)
        ));
    }
}

#[test]
fn adapter_builds_from_parameters_and_executes_match_translation_nonmatch_and_determinism() {
    let (executable, standard) = executable_and_standard();
    let standard_outcome = execute(&executable, &standard, false);
    assert_complete(&standard_outcome, true);
    assert_eq!(standard_outcome, execute(&executable, &standard, false));

    let translated_outcome = execute(&executable, &frame(1280, 720, 3, false), false);
    assert_complete(&translated_outcome, true);

    let blank_outcome = execute(&executable, &frame(1280, 720, 0, true), false);
    assert_complete(&blank_outcome, false);
    let OperatorOutcome::Completed {
        output,
        visualization,
        ..
    } = &blank_outcome
    else {
        unreachable!()
    };
    assert_eq!(
        output.fields.len(),
        7,
        "nonmatch retains the complete formal output"
    );
    let Visualization::Primitives(primitives) = visualization else {
        unreachable!()
    };
    let template_points = executable.parameters.template.edge_points();
    let expected = match &primitives[1].geometry {
        VisualizationGeometry::PixelPointSet(points) => points.points(),
        _ => unreachable!(),
    };
    assert_eq!(expected.len(), template_points.len());
    assert!(
        expected
            .iter()
            .zip(template_points)
            .all(
                |(actual, original)| actual.x().get() == f64::from(original.x)
                    && actual.y().get() == f64::from(original.y)
            )
    );
    let best = match &primitives[2].geometry {
        VisualizationGeometry::PixelPointSet(points) => points.points(),
        _ => unreachable!(),
    };
    let missing = match &primitives[3].geometry {
        VisualizationGeometry::PixelPointSet(points) => points.points(),
        _ => unreachable!(),
    };
    assert!(
        !missing.is_empty(),
        "normal nonmatch must expose missing points"
    );
    assert_eq!(
        missing, best,
        "blank-frame missing points retain transformed order"
    );
}

#[test]
fn completed_outcome_filters_outside_transformed_points_without_clamping_or_reclassification() {
    let (executable, standard) = executable_and_standard();
    let result = MatchResult {
        matched: false,
        score: 1.0,
        translation_x: 0.0,
        translation_y: 0.0,
        rotation_deg: 0.0,
        edge_coverage: 0.5,
        missing_ratio: 0.5,
        extra_edge_ratio: 0.0,
        transformed_template_points: vec![
            TransformedPoint { x: -1, y: 4 },
            TransformedPoint { x: 7, y: 8 },
            TransformedPoint { x: 9, y: 10 },
            TransformedPoint { x: 1280, y: 9 },
        ],
        missing_template_points: vec![
            TransformedPoint { x: 1280, y: 9 },
            TransformedPoint { x: 9, y: 10 },
            TransformedPoint { x: 7, y: 8 },
            TransformedPoint { x: -1, y: 4 },
        ],
    };
    let stage = StageId::new("shape").unwrap();
    let OperatorOutcome::Completed {
        output,
        visualization,
        ..
    } = completed_outcome(&stage, &standard, result, &executable.parameters)
    else {
        unreachable!()
    };
    assert_eq!(output.fields.len(), 7);
    let Visualization::Primitives(primitives) = visualization else {
        unreachable!()
    };
    for (index, semantic) in [
        VisualizationSemantic::SearchRegion,
        VisualizationSemantic::ExpectedTemplate,
        VisualizationSemantic::BestMatch,
        VisualizationSemantic::MissingTemplate,
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(&primitives[index].semantic, semantic);
    }
    let coordinates = |index: usize| {
        let VisualizationGeometry::PixelPointSet(points) = &primitives[index].geometry else {
            unreachable!()
        };
        points
            .points()
            .iter()
            .map(|point| (point.x().get(), point.y().get()))
            .collect::<Vec<_>>()
    };
    assert_eq!(coordinates(2), [(7.0, 8.0), (9.0, 10.0)]);
    assert_eq!(coordinates(3), [(9.0, 10.0), (7.0, 8.0)]);
}

#[test]
fn adapter_passes_the_same_observer_and_pre_cancel_returns_only_cancelled() {
    // Internal checkpoint coverage belongs to frozen preprocess/matching tests; the adapter passes
    // this exact observer to match_shape_template and never constructs partial output on Cancelled.
    let (executable, standard) = executable_and_standard();
    assert_eq!(
        execute(&executable, &standard, true),
        OperatorOutcome::Cancelled
    );
}

#[test]
fn actual_frame_dimension_mismatch_is_preprocessing_failed() {
    let (executable, _) = executable_and_standard();
    let OperatorOutcome::Failed(error) = execute(&executable, &frame(640, 360, 0, false), false)
    else {
        panic!("dimension mismatch must fail")
    };
    assert_eq!(
        error.code,
        "operator.shape_template_match.execution.preprocessing_failed"
    );
}

#[test]
fn matching_error_mapping_is_closed_and_invalid_parameters_panic() {
    for error in [
        MatchingError::DimensionMismatch,
        MatchingError::Preprocess(ExtractionError::NoEdges),
    ] {
        let OperatorOutcome::Failed(mapped) = map_matching_error(error) else {
            panic!("matching failure must map to operator failure")
        };
        assert_eq!(
            mapped.code,
            "operator.shape_template_match.execution.preprocessing_failed"
        );
    }
    let OperatorOutcome::Failed(mapped) = map_matching_error(MatchingError::Preprocess(
        ExtractionError::ArithmeticOverflow,
    )) else {
        panic!("capacity failure expected")
    };
    assert_eq!(
        mapped.code,
        "operator.shape_template_match.execution.internal_capacity_exceeded"
    );

    assert!(
        std::panic::catch_unwind(|| map_matching_error(MatchingError::InvalidParameters)).is_err()
    );
}
