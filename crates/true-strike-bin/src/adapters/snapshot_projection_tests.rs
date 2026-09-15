use std::{path::PathBuf, sync::Arc};

use super::presentation::builtin_registry;
use crate::{
    app_controller::{
        snapshot::{
            CameraStatus, CommandStatus, ProductionStageVisualization, Screen, compose_snapshot,
        },
        state::{AppState, ApplicationLifecycle, EditMode, ProductionMode},
    },
    camera::message::CameraActorProjection,
    domain::id::{ModeSessionIdGenerator, OperatorId, SchemeId, StageId},
    inspection_runtime::message::InspectionActorProjection,
    scheme::{
        DecisionRule, FiniteF64, InspectionSchemeConfig, OperatorRegistry, ParameterValue,
        StageConfig, build_inspection_plan,
    },
};

fn finite(value: f64) -> ParameterValue {
    ParameterValue::Float64(FiniteF64::new(value).unwrap())
}

fn color_stage(value: &str, enabled: bool, roi_x: f64) -> StageConfig {
    StageConfig {
        stage_id: StageId::new(value).unwrap(),
        display_name: format!("Stage {value}"),
        operator_id: crate::builtin_operators::color_mean_match::descriptor()
            .config
            .operator_id,
        enabled,
        parameters: ParameterValue::Object(vec![
            (
                "roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), finite(roi_x)),
                    ("y".into(), finite(0.0)),
                    ("width".into(), finite(0.2)),
                    ("height".into(), finite(0.3)),
                ]),
            ),
            (
                "target".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), finite(0.0)),
                    ("s".into(), finite(0.0)),
                    ("v".into(), finite(0.0)),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), finite(0.0)),
                    ("s".into(), finite(0.0)),
                    ("v".into(), finite(0.0)),
                ]),
            ),
        ]),
    }
}

fn production_state_with_stages(stages: Vec<StageConfig>) -> AppState {
    let config = InspectionSchemeConfig {
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 4,
        name: "Owned scheme".into(),
        stages,
        decision_rule: DecisionRule::AlwaysPass,
    };
    let plan = build_inspection_plan(
        &config,
        &OperatorRegistry::formal(crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD),
    )
    .unwrap();
    AppState::ProductionMode(ProductionMode {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        config_path: PathBuf::from("scheme.json"),
        loaded_config: config,
        production_plan: Arc::new(plan),
        presentation: None,
    })
}

fn edit_state() -> AppState {
    AppState::EditMode(EditMode {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        config_path: PathBuf::from("draft.json"),
        draft_config: InspectionSchemeConfig {
            scheme_id: SchemeId::new("draft").unwrap(),
            revision: 1,
            name: "Draft scheme".into(),
            stages: vec![],
            decision_rule: DecisionRule::AlwaysPass,
        },
        draft_version: 3,
        presentation: None,
    })
}

fn snapshot(state: &AppState) -> crate::app_controller::snapshot::AppViewSnapshot {
    compose_snapshot(
        ApplicationLifecycle::Running,
        Some(state),
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
        &builtin_registry(),
    )
}

#[test]
fn migrated_snapshot_starting_and_production_owned_fields_are_composed() {
    let starting = compose_snapshot(
        ApplicationLifecycle::Starting,
        None,
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
        &builtin_registry(),
    );
    assert_eq!(starting.camera_status, CameraStatus::Starting);

    let state = production_state_with_stages(vec![]);
    let snapshot = snapshot(&state);
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.config_path, PathBuf::from("scheme.json"));
    assert_eq!(screen.scheme_id.as_str(), "scheme");
    assert_eq!(screen.scheme_revision, 4);
    assert_eq!(screen.scheme_name, "Owned scheme");
    assert!(screen.presentation.is_none());
    assert!(screen.stages.is_empty());
}

#[test]
fn migrated_snapshot_filters_enabled_stages_preserving_order_roi_and_ownership() {
    let mut state = production_state_with_stages(vec![
        color_stage("first", true, 0.1),
        color_stage("disabled", false, 0.2),
        color_stage("last", true, 0.3),
    ]);
    let snapshot = snapshot(&state);
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.stages.len(), 2);
    assert_eq!(screen.stages[0].stage_id.as_str(), "first");
    assert_eq!(screen.stages[0].display_name, "Stage first");
    assert_eq!(
        screen.stages[0].visualization,
        ProductionStageVisualization::ColorRoi(crate::domain::geometry::NormalizedRoi {
            x: 0.1,
            y: 0.0,
            width: 0.2,
            height: 0.3,
        })
    );
    assert!(screen.stages[0].enabled);
    assert_eq!(screen.stages[1].stage_id.as_str(), "last");
    assert!(matches!(
        screen.stages[1].visualization,
        ProductionStageVisualization::ColorRoi(crate::domain::geometry::NormalizedRoi {
            x: 0.3,
            ..
        })
    ));

    let AppState::ProductionMode(mode) = &mut state else {
        unreachable!()
    };
    mode.loaded_config.stages.clear();
    assert_eq!(screen.stages.len(), 2);
}

#[test]
fn migrated_snapshot_unknown_operator_does_not_parse_parameters_and_has_no_visualization() {
    let mut state = production_state_with_stages(vec![]);
    let AppState::ProductionMode(mode) = &mut state else {
        unreachable!()
    };
    mode.loaded_config.stages.push(StageConfig {
        stage_id: StageId::new("other").unwrap(),
        display_name: "Other visualization".into(),
        operator_id: OperatorId::new("registered_other").unwrap(),
        enabled: true,
        parameters: ParameterValue::Bool(true),
    });

    let snapshot = snapshot(&state);
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.stages[0].display_name, "Other visualization");
    assert_eq!(
        screen.stages[0].visualization,
        ProductionStageVisualization::None
    );
}

#[test]
fn migrated_snapshot_edit_display_name_remains_owned_after_source_drop() {
    let mut state = edit_state();
    let AppState::EditMode(mode) = &mut state else {
        unreachable!()
    };
    mode.draft_config
        .stages
        .push(color_stage("draft_stage", true, 0.1));
    let snapshot = snapshot(&state);
    drop(state);
    let Screen::Edit(screen) = snapshot.screen else {
        panic!("edit screen expected");
    };
    assert_eq!(screen.draft.stages[0].display_name, "Stage draft_stage");
}
