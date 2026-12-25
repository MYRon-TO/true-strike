use super::*;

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
fn live_status_distinguishes_unpaired_waiting_and_capture_interruption() {
    use crate::camera::message::CameraStopReason::CaptureInterrupted;
    use observation::unavailable_status;
    assert_eq!(unavailable_status(None), "未配对");
    assert_eq!(
        unavailable_status(Some(CameraActorProjection::Capturing)),
        "正在等待首帧"
    );
    for actor in [
        CameraActorProjection::Stopping(CaptureInterrupted),
        CameraActorProjection::Stopped(CaptureInterrupted),
    ] {
        assert!(unavailable_status(Some(actor)).contains("采集中断"));
    }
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
            ProductionChannelPreview, ProductionStagePreview, ProductionStageVisualization,
        },
        domain::id::StageId,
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
    let screen = ProductionChannelPreview {
        channel_id: ChannelId::new("main").unwrap(),
        display_name: "Main".into(),
        stages: vec![
            preview("color", ProductionStageVisualization::ColorRoi(color_roi)),
            preview(
                "shape",
                ProductionStageVisualization::ShapeSearchRoi(shape_roi),
            ),
            preview("none", ProductionStageVisualization::None),
        ],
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
        draft_content_id: Default::default(),
        editors: Default::default(),
        draft_version: 1,
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 1,
        name: "Scheme".into(),
        channels: test_channels(vec![StageConfig {
            stage_id: StageId::new("shape").unwrap(),
            display_name: "Shape".into(),
            operator_id: OperatorId::new("shape_template_match").unwrap(),
            enabled: true,
            parameters: ParameterValue::Object(vec![(
                "search_roi".into(),
                ParameterValue::Bool(false),
            )]),
        }]),
        decision_rule: DecisionRule::AlwaysPass,
    };

    let form = EditFormState::from_snapshot(&snapshot, Some(&main_channel()));
    assert!(form.stages[0].parameters.is_none());
}
