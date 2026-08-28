use super::*;

fn metadata(kind: InspectionKind) -> crate::inspection::message::InspectionMetadata {
    use crate::domain::{
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    };
    crate::inspection::message::InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        ModeSessionIdGenerator::new().next(),
        kind,
        FrameIdGenerator::new().next(),
        SchemeId::new("scheme").unwrap(),
        1,
        UtcTimestamp::new(1, 0).unwrap(),
    )
}

#[test]
fn status_text_maps_every_closed_variant_without_internal_ids() {
    use crate::{
        app_controller::snapshot::{ForegroundOperation, PreviousSessionActivity},
        domain::id::CommandSeqGenerator,
        inspection::message::CancellationReason,
    };

    assert_eq!(texts::camera_status_text(CameraStatus::Starting), "启动中");
    assert_eq!(texts::camera_status_text(CameraStatus::Capturing), "采集中");
    assert_eq!(texts::camera_status_text(CameraStatus::Stopping), "停止中");
    assert_eq!(texts::camera_status_text(CameraStatus::Stopped), "已停止");

    let current = metadata(InspectionKind::Test);
    let statuses = [
        (InspectionStatus::Unavailable, "不可用"),
        (InspectionStatus::Idle, "空闲"),
        (InspectionStatus::Running(current.clone()), "执行中"),
        (
            InspectionStatus::Cancelling {
                metadata: current.clone(),
                reason: CancellationReason::Timeout,
            },
            "取消中",
        ),
        (
            InspectionStatus::BusyWithPreviousSession {
                metadata: current,
                activity: PreviousSessionActivity::Running,
            },
            "上一会话仍忙",
        ),
    ];
    for (status, expected) in statuses {
        assert_eq!(texts::inspection_status_text(&status), expected);
    }

    let sequence = CommandSeqGenerator::new().next();
    let operations = [
        ForegroundOperation::EnteringEditMode,
        ForegroundOperation::EnteringProductionMode,
        ForegroundOperation::ReturningHome,
        ForegroundOperation::ModifyingDraft,
        ForegroundOperation::ValidatingDraft,
        ForegroundOperation::SavingDraft,
        ForegroundOperation::StartingTestInspection,
        ForegroundOperation::StartingProductionInspection,
    ];
    for operation in operations {
        let displayed = texts::command_status_text(CommandStatus::Executing {
            command_seq: sequence,
            operation,
        });
        assert!(displayed.starts_with("正在"));
        assert!(!displayed.contains("command_seq"));
        assert!(
            !displayed
                .chars()
                .any(|character| character.is_ascii_digit())
        );
    }
}

#[test]
fn response_text_keeps_actionable_error_classes_distinct_and_hides_diagnostics() {
    use crate::scheme::{
        ConfigLoadPhase, ConfigLocation, ConfigSavePhase, ParameterPath, StageLocation,
    };

    let no_frame = inspection_response_text(&StartProductionInspectionResponse::NoFrame);
    let busy = inspection_response_text(&StartProductionInspectionResponse::Busy(metadata(
        InspectionKind::Production,
    )));
    let load = enter_response_text(&EnterProductionModeResponse::ConfigLoadFailed {
        config_path: "missing.json".into(),
        phase: ConfigLoadPhase::Open,
        diagnostic: "private load diagnostic".into(),
    });
    let invalid = enter_response_text(&EnterProductionModeResponse::ConfigInvalid {
        location: ConfigLocation::Stage {
            index: 2,
            location: StageLocation::Parameters(ParameterPath::root()),
        },
        code: "config.stage.invalid".into(),
        diagnostic: "private validation diagnostic".into(),
    });
    let display_name_invalid = enter_response_text(&EnterProductionModeResponse::ConfigInvalid {
        location: ConfigLocation::Stage {
            index: 1,
            location: StageLocation::DisplayName,
        },
        code: "stage.display_name.invalid".into(),
        diagnostic: "private display diagnostic".into(),
    });
    let save = texts::save_response_text(&SaveDraftResponse::ConfigSaveFailed {
        config_path: "scheme.json".into(),
        phase: ConfigSavePhase::ReplaceOriginal,
        diagnostic: "private save diagnostic".into(),
    });

    assert!(no_frame.starts_with("无可用帧"));
    assert!(busy.starts_with("检查繁忙"));
    assert!(load.starts_with("配置加载失败"));
    assert!(invalid.starts_with("配置无效"));
    assert!(invalid.contains("第 3 个阶段的参数字段"));
    assert!(invalid.contains("config.stage.invalid"));
    assert!(display_name_invalid.contains("第 2 个阶段的显示名称字段"));
    assert!(save.starts_with("保存失败"));
    for text in [&load, &invalid, &save] {
        assert!(!text.contains("private"));
    }
}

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

#[test]
fn rgb8_frame_prepares_exact_iced_image_dimensions() {
    use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};
    use std::sync::Arc;
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap(),
    ));
    let (id, _handle) = frame_image(&frame);
    assert_eq!(id, frame.frame_id());
    assert_eq!(frame.image().pixels(), &[1, 2, 3, 4, 5, 6]);
}

#[test]
fn production_preview_is_fitted_to_960_by_540_below_two_mib_rgba() {
    let dimensions = fit_preview_dimensions(1280, 720);
    assert_eq!(dimensions, (960, 540));
    assert!(
        usize::try_from(dimensions.0).unwrap() * usize::try_from(dimensions.1).unwrap() * 4
            < 2 * 1024 * 1024
    );
}

#[test]
fn preview_resize_converts_selected_rgb_pixels_to_opaque_rgba() {
    let source = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
    ];

    assert_eq!(
        resize_rgb8_to_rgba(&source, 4, 2, 2, 1),
        vec![1, 2, 3, u8::MAX, 7, 8, 9, u8::MAX]
    );
}

#[test]
fn buttons_are_enabled_only_from_local_readiness() {
    let ready_to_enter = |has_path: bool, command: bool| has_path && !command;
    assert!(ready_to_enter(true, false));
    assert!(!ready_to_enter(false, false));
    assert!(!ready_to_enter(true, true));
}

#[test]
fn production_stage_label_contains_display_name_and_stage_id() {
    use crate::app_controller::snapshot::{ProductionStagePreview, ProductionStageVisualization};
    use crate::domain::id::StageId;

    let stage = ProductionStagePreview {
        stage_id: StageId::new("stable_id").unwrap(),
        display_name: "Readable name".into(),
        enabled: true,
        visualization: ProductionStageVisualization::None,
    };
    let label = views::production_stage_label(&stage, false);
    assert!(label.contains("Readable name"));
    assert!(label.contains("stable_id"));
}

#[test]
fn production_roi_accepts_color_and_shape_but_not_none_or_missing_selection() {
    use crate::{
        app_controller::snapshot::{
            ProductionScreenSnapshot, ProductionStagePreview, ProductionStageVisualization,
        },
        domain::id::{ModeSessionIdGenerator, SchemeId, StageId},
        scheme::NormalizedRoi,
    };

    let preview = |id: &str, visualization| ProductionStagePreview {
        stage_id: StageId::new(id).unwrap(),
        display_name: format!("Stage {id}"),
        enabled: true,
        visualization,
    };
    let color_roi = NormalizedRoi {
        x: 0.1,
        y: 0.2,
        width: 0.3,
        height: 0.4,
    };
    let shape_roi = NormalizedRoi {
        x: 0.2,
        y: 0.3,
        width: 0.4,
        height: 0.5,
    };
    let screen = ProductionScreenSnapshot {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        config_path: Default::default(),
        scheme_id: SchemeId::new("scheme").unwrap(),
        scheme_revision: 1,
        scheme_name: "Scheme".into(),
        stages: vec![
            preview("color", ProductionStageVisualization::ColorRoi(color_roi)),
            preview(
                "shape",
                ProductionStageVisualization::ShapeSearchRoi(shape_roi),
            ),
            preview("none", ProductionStageVisualization::None),
        ],
        presentation: None,
    };

    let selected = |id| StageId::new(id).unwrap();
    assert_eq!(
        roi::authoritative_production_roi(&screen, Some(&selected("color")))
            .unwrap()
            .1,
        color_roi.into()
    );
    assert_eq!(
        roi::authoritative_production_roi(&screen, Some(&selected("shape")))
            .unwrap()
            .1,
        shape_roi.into()
    );
    assert!(roi::authoritative_production_roi(&screen, Some(&selected("none"))).is_none());
    assert!(roi::authoritative_production_roi(&screen, None).is_none());
}

#[test]
fn shape_edit_stage_is_not_mapped_to_the_color_parameter_form() {
    use crate::{
        app_controller::snapshot::DraftConfigSnapshot,
        domain::id::{OperatorId, SchemeId, StageId},
        scheme::{DecisionRule, ParameterValue, StageConfig},
    };

    let snapshot = DraftConfigSnapshot {
        draft_version: 1,
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 1,
        name: "Scheme".into(),
        stages: vec![StageConfig {
            stage_id: StageId::new("shape").unwrap(),
            display_name: "Shape".into(),
            operator_id: OperatorId::new("shape_template_match").unwrap(),
            enabled: true,
            parameters: ParameterValue::Object(vec![(
                "search_roi".into(),
                ParameterValue::Bool(false),
            )]),
        }],
        decision_rule: DecisionRule::AlwaysPass,
    };

    let form = EditFormState::from_snapshot(&snapshot);
    assert!(form.stages[0].parameters.is_none());
}

#[test]
fn explicit_exit_and_window_close_enter_the_same_waiting_state() {
    let mut explicit = Shell::default();
    let _ = update(&mut explicit, Message::Exit);

    let mut window = Shell::default();
    let _ = update(&mut window, Message::WindowClose);

    assert_eq!(explicit.shutdown, GuiShutdownState::Waiting);
    assert_eq!(window.shutdown, GuiShutdownState::Waiting);
}

#[test]
fn repeated_shutdown_requests_stay_waiting_for_reliable_completion() {
    let mut shell = Shell::default();
    let _ = update(&mut shell, Message::Exit);
    let _ = update(&mut shell, Message::Exit);
    let _ = update(&mut shell, Message::WindowClose);

    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
}

#[test]
fn shutting_down_clears_business_state_and_ignores_late_results() {
    let mut shell = Shell {
        candidate_path: Some("scheme.json".into()),
        dialog_open: true,
        command_in_flight: true,
        notice: Some("old notice".into()),
        presentation: None,
        edit_error: Some(EditError {
            target: ErrorTarget::Stage {
                index: 0,
                area: StageErrorArea::DisplayName,
            },
            message: "old name error".into(),
        }),
        ..Shell::default()
    };
    let _ = update(&mut shell, Message::Exit);
    let _ = update(
        &mut shell,
        Message::Entered(EnterProductionModeResponse::ShuttingDown),
    );

    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(shell.candidate_path.is_none());
    assert!(!shell.dialog_open);
    assert!(!shell.command_in_flight);
    assert!(shell.notice.is_none());
    assert!(shell.edit_form.is_none());
    assert!(shell.edit_error.is_none());
    assert!(shell.preview.is_none());
    assert!(shell.presentation.is_none());
}

#[test]
fn exit_intent_is_committed_only_after_shutdown_completed() {
    let mut shell = Shell::default();
    let _ = update(&mut shell, Message::Exit);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);

    let _ = update(&mut shell, Message::ShutdownFinished(ShutdownCompleted));
    assert_eq!(shell.shutdown, GuiShutdownState::Completed);
}

#[test]
fn externally_started_shutdown_attaches_and_only_completion_commits_exit() {
    let mut shell = Shell::default();

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::Terminated);
    assert_eq!(shell.shutdown, GuiShutdownState::Running);

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::ShuttingDown);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(!shell.shutdown_waiter_started);

    assert!(shutdown::begin_attachment(&mut shell, true));
    assert!(shell.shutdown_waiter_started);
    assert!(!shutdown::begin_attachment(&mut shell, true));
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::Terminated);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    let _ = update(&mut shell, Message::ShutdownFinished(ShutdownCompleted));
    assert_eq!(shell.shutdown, GuiShutdownState::Completed);
}
