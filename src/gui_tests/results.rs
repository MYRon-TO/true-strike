use super::*;

#[test]
fn result_display_distinguishes_pass_fail_and_execution_failure() {
    use crate::{
        domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp},
        inspection::{
            presentation::{InspectionPresentation, InspectionPresentationOutcome},
            result::{
                DecisionRuleKind, InspectionCoreOutput, InspectionDecision, InspectionError,
                Visualization,
            },
        },
    };
    use std::sync::Arc;

    let presentation = |kind, outcome| {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
        ));
        InspectionPresentation::new(metadata(kind), frame, vec![], outcome)
    };
    let completed = |decision| {
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        })
    };
    let pass = presentation(InspectionKind::Test, completed(InspectionDecision::Pass));
    let fail = presentation(
        InspectionKind::Production,
        completed(InspectionDecision::Fail),
    );
    let failed = presentation(
        InspectionKind::Test,
        InspectionPresentationOutcome::Failed(InspectionError::DecisionEvaluationFailed {
            decision_rule_kind: DecisionRuleKind::Expression,
            code: "decision.failed".into(),
            diagnostic: "private execution diagnostic".into(),
        }),
    );
    let empty_primitives = presentation(
        InspectionKind::Test,
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::Primitives(vec![]),
        }),
    );

    assert_eq!(
        result_views::result_tone(&pass),
        result_views::ResultTone::Pass
    );
    assert_eq!(
        result_views::result_tone(&fail),
        result_views::ResultTone::Fail
    );
    assert_eq!(
        result_views::result_tone(&failed),
        result_views::ResultTone::Failed
    );
    assert_eq!(
        result_views::visualization_state(&pass),
        result_views::VisualizationState::None
    );
    assert_eq!(
        result_views::visualization_state(&empty_primitives),
        result_views::VisualizationState::None
    );
    assert_eq!(
        result_views::visualization_state(&failed),
        result_views::VisualizationState::Failed
    );
    assert!(roi::inspection_render_input(&failed).primitives.is_empty());
    let unrelated_latest = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(2, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(7, 5, vec![255; 105]).unwrap(),
    );
    assert_eq!(
        (
            unrelated_latest.image().width().get(),
            unrelated_latest.image().height().get()
        ),
        (7, 5)
    );
    assert_eq!(
        roi::inspection_render_input(&pass).frame_dimensions,
        iced::Size::new(1, 1)
    );
    let InspectionPresentationOutcome::Failed(error) = failed.outcome() else {
        panic!("expected failed presentation");
    };
    let (summary, code) = result_views::inspection_error_display(error);
    assert!(summary.contains("判定规则"));
    assert_eq!(code, "decision.failed");
    assert!(!summary.contains("private execution diagnostic"));
}

#[test]
fn result_stage_names_are_resolved_by_pinned_stage_id_even_when_names_repeat() {
    use crate::inspection::presentation::{
        InspectionPresentation, InspectionPresentationOutcome, PresentationStageIdentity,
    };
    use crate::inspection::result::{InspectionCoreOutput, InspectionDecision, Visualization};

    let first = StageId::new("first").unwrap();
    let second = StageId::new("second").unwrap();
    let frame = Arc::new(Frame::new(
        crate::domain::id::FrameIdGenerator::new().next(),
        crate::domain::time::UtcTimestamp::new(1, 0).unwrap(),
        crate::domain::frame::Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let presentation = InspectionPresentation::new(
        metadata(InspectionKind::Test),
        frame,
        vec![
            PresentationStageIdentity::new(first.clone(), "重复名称".into()),
            PresentationStageIdentity::new(second.clone(), "重复名称".into()),
        ],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }),
    );

    assert_eq!(
        result_views::stage_label(&presentation, &first),
        "重复名称 (first)"
    );
    assert_eq!(
        result_views::stage_label(&presentation, &second),
        "重复名称 (second)"
    );
}

#[test]
#[should_panic(expected = "missing its pinned stage identity")]
fn missing_presentation_stage_identity_is_an_internal_contract_break() {
    use crate::inspection::presentation::{InspectionPresentation, InspectionPresentationOutcome};
    use crate::inspection::result::{InspectionCoreOutput, InspectionDecision, Visualization};
    let frame = Arc::new(Frame::new(
        crate::domain::id::FrameIdGenerator::new().next(),
        crate::domain::time::UtcTimestamp::new(1, 0).unwrap(),
        crate::domain::frame::Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let presentation = InspectionPresentation::new(
        metadata(InspectionKind::Test),
        frame,
        vec![],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }),
    );
    let _ = result_views::stage_label(&presentation, &StageId::new("missing").unwrap());
}

#[test]
fn result_flash_is_visible_for_three_seconds_and_same_result_does_not_restart_it() {
    use crate::{
        domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp},
        inspection::{
            presentation::{InspectionPresentation, InspectionPresentationOutcome},
            result::{InspectionCoreOutput, InspectionDecision, Visualization},
        },
    };
    use std::{sync::Arc, time::Instant};

    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let presentation = InspectionPresentation::new(
        metadata(InspectionKind::Test),
        frame,
        vec![],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }),
    );
    let started = Instant::now();
    let mut flash = result_views::ResultFlash::default();

    flash.observe(Some(&presentation), started);
    assert_eq!(flash.tone(), Some(result_views::ResultTone::Pass));
    flash.expire(started + result_views::RESULT_FLASH_DURATION - Duration::from_millis(1));
    assert_eq!(flash.tone(), Some(result_views::ResultTone::Pass));

    flash.observe(
        Some(&presentation),
        started + result_views::RESULT_FLASH_DURATION - Duration::from_millis(1),
    );
    flash.expire(started + result_views::RESULT_FLASH_DURATION);
    assert_eq!(flash.tone(), None);
}
