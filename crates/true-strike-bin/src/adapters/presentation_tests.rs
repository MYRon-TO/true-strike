use super::*;
use crate::{
    application::{
        authoring::{
            AuthoringToken, PixelBounds, ShapeCandidatePreview, ShapePreprocessing,
            ShapeTemplateCandidate,
        },
        editing::StoredCandidate,
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator, SchemeId, StageId},
        time::UtcTimestamp,
    },
    scheme::DecisionRule,
    shape::template::{EdgePoint, ShapeTemplate},
};

fn values() -> ShapeEditorValues {
    ShapeEditorValues {
        search_roi: crate::domain::geometry::NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        low_threshold: 112,
        high_threshold: 224,
        maximum_translation_x_px: 15,
        maximum_translation_y_px: 15,
        maximum_rotation_deg: 5.0,
        maximum_match_distance: 3.0,
        minimum_edge_coverage: 0.77,
        maximum_missing_ratio: 0.23,
    }
}
fn template(y: u16) -> ShapeTemplate {
    ShapeTemplate::new(1280, 720, (0..32).map(|x| EdgePoint { x, y }).collect()).unwrap()
}
fn config() -> InspectionSchemeConfig {
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 1,
        name: "Draft".into(),
        decision_rule: DecisionRule::AlwaysPass,
        channels: vec![crate::scheme::ChannelConfig {
            channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![StageConfig {
                stage_id: StageId::new("shape").unwrap(),
                display_name: "Original".into(),
                operator_id: shape_template_match::descriptor().config.operator_id,
                enabled: false,
                parameters: shape_template_match::authoring::build_new_parameters(
                    template(0),
                    shape_values(values()),
                )
                .unwrap(),
            }],
        }],
    }
}
fn candidate(stage_id: Option<StageId>) -> ShapeTemplateCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    ShapeTemplateCandidate::new(
        AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            4,
            crate::domain::id::ChannelId::new("main").unwrap(),
            frame.frame_id(),
            shape_template_match::descriptor().config.operator_id,
            stage_id,
        ),
        values().search_roi,
        ShapePreprocessing {
            low_threshold: 112,
            high_threshold: 224,
        },
        ShapeCandidatePreview {
            canonical_width: 1280,
            canonical_height: 720,
            edge_points: (0..32)
                .map(|x| crate::application::authoring::PixelPoint { x, y: 1 })
                .collect(),
            bounds: PixelBounds {
                min_x: 0,
                min_y: 1,
                max_x: 31,
                max_y: 1,
            },
            edge_count: 32,
            edge_density: 0.1,
            raw_edge_count: 32,
            border_filtered_edge_count: 32,
            border_filtered_edge_ratio: 1.0,
        },
        frame,
        template(1),
    )
}

#[test]
fn ordinary_shape_edit_preserves_template_and_projects_typed_values() {
    let config = config();
    let mut changed = values();
    changed.maximum_rotation_deg = 7.0;
    let request = EditRequest::UpdateShape {
        stage_id: config.channels[0].stages[0].stage_id.clone(),
        values: changed,
    };
    let DraftMutation::ReplaceStageParameters { parameters, .. } =
        builtin_registry().edit(&config, &request, None).unwrap()
    else {
        panic!();
    };
    let parsed = shape_template_match::authoring::parse_authoring_parameters(&parameters).unwrap();
    assert_eq!(parsed.template, template(0));
    assert_eq!(parsed.match_parameters.maximum_rotation_deg, 7.0);
    let mut stage = config.channels[0].stages[0].clone();
    stage.parameters = parameters;
    let EditorValues::Shape(projected, summary) = builtin_registry().editor_values(&stage) else {
        panic!();
    };
    assert_eq!(projected, changed);
    assert_eq!(summary.edge_count, 32);
}

#[test]
fn existing_shape_confirmation_is_one_replacement_preserving_six_match_values() {
    let config = config();
    let candidate = candidate(Some(config.channels[0].stages[0].stage_id.clone()));
    let mut local = values();
    local.maximum_rotation_deg = 7.0;
    let request = EditRequest::ConfirmShape {
        channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
        token: candidate.token().clone(),
        stage_id: config.channels[0].stages[0].stage_id.clone(),
        display_name: "ignored".into(),
        values: local,
    };
    let stored = StoredCandidate::Shape(candidate);
    let DraftMutation::ReplaceStageParameters {
        stage_id,
        parameters,
    } = builtin_registry()
        .edit(&config, &request, Some(&stored))
        .unwrap()
    else {
        panic!();
    };
    let parsed = shape_template_match::authoring::parse_authoring_parameters(&parameters).unwrap();
    assert_eq!(stage_id, config.channels[0].stages[0].stage_id);
    assert_eq!(parsed.template, template(1));
    assert_eq!(
        parsed.match_parameters,
        shape_values(values()).match_parameters
    );
    assert_eq!(config.channels[0].stages[0].display_name, "Original");
    assert!(!config.channels[0].stages[0].enabled);
}

#[test]
fn new_shape_confirmation_pins_roi_and_thresholds_and_builds_one_insert() {
    let config = config();
    let candidate = candidate(None);
    let stored = StoredCandidate::Shape(candidate.clone());
    let stage_id = StageId::new("new").unwrap();
    let mut local = values();
    local.maximum_rotation_deg = 7.0;
    let request = |values| EditRequest::ConfirmShape {
        channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
        token: candidate.token().clone(),
        stage_id: stage_id.clone(),
        display_name: "New".into(),
        values,
    };
    let mut wrong_channel = request(local);
    let EditRequest::ConfirmShape { channel_id, .. } = &mut wrong_channel else {
        unreachable!()
    };
    *channel_id = crate::domain::id::ChannelId::new("other").unwrap();
    assert!(
        builtin_registry()
            .edit(&config, &wrong_channel, Some(&stored))
            .is_err()
    );
    let DraftMutation::InsertStage {
        channel_id,
        stage,
        before_stage_id,
    } = builtin_registry()
        .edit(&config, &request(local), Some(&stored))
        .unwrap()
    else {
        panic!();
    };
    assert_eq!(channel_id.as_str(), "main");
    assert!(before_stage_id.is_none());
    assert_eq!(stage.stage_id, stage_id);
    assert!(stage.enabled);
    let parsed =
        shape_template_match::authoring::parse_authoring_parameters(&stage.parameters).unwrap();
    assert_eq!(parsed.template, template(1));
    assert_eq!(parsed.match_parameters.maximum_rotation_deg, 7.0);
    local.low_threshold += 1;
    assert!(
        builtin_registry()
            .edit(&config, &request(local), Some(&stored))
            .is_err()
    );
    local = values();
    local.search_roi.width = 0.5;
    assert!(
        builtin_registry()
            .edit(&config, &request(local), Some(&stored))
            .is_err()
    );
}

#[test]
fn application_input_bounds_and_defaults_match_builtin_contracts() {
    use crate::application::editing as ui;
    assert_eq!(
        ui::MAX_TRANSLATION_PX,
        shape_template_match::MAX_TRANSLATION_PX
    );
    assert_eq!(ui::MAX_ROTATION_DEG, shape_template_match::MAX_ROTATION_DEG);
    assert_eq!(
        ui::MAX_MATCH_DISTANCE_PX,
        shape_template_match::MAX_MATCH_DISTANCE_PX
    );
    assert_eq!(
        ui::MAX_COVERAGE_RATIO,
        shape_template_match::MAX_COVERAGE_RATIO
    );
    assert_eq!(
        ui::MAX_GRADIENT_THRESHOLD,
        shape_template_match::MAX_GRADIENT_THRESHOLD
    );
    assert_eq!(
        ui::RECOMMENDED_LOW_THRESHOLD,
        shape_template_match::RECOMMENDED_LOW_THRESHOLD
    );
    assert_eq!(
        ui::RECOMMENDED_HIGH_THRESHOLD,
        shape_template_match::RECOMMENDED_HIGH_THRESHOLD
    );
    assert_eq!(
        ui::RECOMMENDED_MAXIMUM_TRANSLATION_X_PX,
        shape_template_match::RECOMMENDED_MAXIMUM_TRANSLATION_X_PX
    );
    assert_eq!(
        ui::RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX,
        shape_template_match::RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX
    );
    assert_eq!(
        ui::RECOMMENDED_MAXIMUM_ROTATION_DEG,
        shape_template_match::RECOMMENDED_MAXIMUM_ROTATION_DEG
    );
    assert_eq!(ui::BLACK_V_THRESHOLD, color_mean_match::BLACK_V_THRESHOLD);
    assert_eq!(
        ui::ACHROMATIC_S_THRESHOLD,
        color_mean_match::ACHROMATIC_S_THRESHOLD
    );
}
