//! Owned, immutable GUI snapshot values and their side-effect-free composition.

use std::{path::PathBuf, sync::Arc};

use crate::scheme::{
    NormalizedRoi,
    operators::{
        color_mean_match::parse_validated, shape_template_match::parse_validated_search_roi,
    },
};
use crate::{
    camera::message::CameraActorProjection,
    domain::id::{CommandSeq, ModeSessionId, SchemeId, StageId},
    inspection::{
        message::{CancellationReason, InspectionActorProjection, InspectionMetadata},
        presentation::InspectionPresentation,
    },
};

use super::state::{AppState, ApplicationLifecycle};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForegroundOperation {
    EnumeratingCameraDevices,
    EnteringProductionMode,
    ReturningHome,
    StartingProductionInspection,
    EnteringEditMode,
    ModifyingDraft,
    ExtractingColorTarget,
    ExtractingShapeTemplate,
    ValidatingDraft,
    SavingDraft,
    StartingTestInspection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandStatus {
    Idle,
    Executing {
        command_seq: CommandSeq,
        operation: ForegroundOperation,
    },
}

#[derive(Clone, Debug)]
pub enum Screen {
    Unavailable,
    Home,
    Edit(EditScreenSnapshot),
    Production(ProductionScreenSnapshot),
}

#[derive(Clone, Debug)]
pub struct ProductionScreenSnapshot {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub scheme_id: SchemeId,
    pub scheme_revision: u64,
    pub scheme_name: String,
    pub stages: Vec<ProductionStagePreview>,
    pub presentation: Option<Arc<InspectionPresentation>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProductionStagePreview {
    pub stage_id: StageId,
    pub display_name: String,
    pub enabled: bool,
    pub visualization: ProductionStageVisualization,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProductionStageVisualization {
    ColorRoi(NormalizedRoi),
    ShapeSearchRoi(NormalizedRoi),
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DraftConfigSnapshot {
    pub draft_version: u64,
    pub scheme_id: SchemeId,
    pub revision: u64,
    pub name: String,
    pub stages: Vec<crate::scheme::StageConfig>,
    pub decision_rule: crate::scheme::DecisionRule,
}

#[derive(Clone, Debug)]
pub struct EditScreenSnapshot {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub draft: DraftConfigSnapshot,
    pub presentation: Option<Arc<InspectionPresentation>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraStatus {
    Starting,
    Capturing,
    Stopping,
    Stopped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreviousSessionActivity {
    Running,
    Cancelling(CancellationReason),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InspectionStatus {
    Unavailable,
    Idle,
    Running(InspectionMetadata),
    Cancelling {
        metadata: InspectionMetadata,
        reason: CancellationReason,
    },
    BusyWithPreviousSession {
        metadata: InspectionMetadata,
        activity: PreviousSessionActivity,
    },
}

#[derive(Clone, Debug)]
pub struct AppViewSnapshot {
    pub lifecycle: ApplicationLifecycle,
    pub screen: Screen,
    pub camera_status: CameraStatus,
    pub inspection_status: InspectionStatus,
    pub command_status: CommandStatus,
}

#[must_use]
pub fn compose_snapshot(
    lifecycle: ApplicationLifecycle,
    app_state: Option<&AppState>,
    camera_projection: CameraActorProjection,
    inspection_projection: &InspectionActorProjection,
    command_status: CommandStatus,
) -> AppViewSnapshot {
    let running_state = match (lifecycle, app_state) {
        (ApplicationLifecycle::Running, Some(state)) => Some(state),
        (ApplicationLifecycle::Running, None) => panic!("Running lifecycle requires AppState"),
        (_, None) => None,
        (_, Some(_)) => panic!("AppState is only valid while lifecycle is Running"),
    };
    AppViewSnapshot {
        lifecycle,
        screen: running_state.map_or(Screen::Unavailable, compose_screen),
        camera_status: compose_camera_status(lifecycle, camera_projection),
        inspection_status: running_state.map_or(InspectionStatus::Unavailable, |state| {
            compose_inspection_status(state, inspection_projection)
        }),
        command_status: if running_state.is_some() {
            command_status
        } else {
            CommandStatus::Idle
        },
    }
}

fn compose_screen(app_state: &AppState) -> Screen {
    match app_state {
        AppState::Home(_) => Screen::Home,
        AppState::EditMode(state) => Screen::Edit(EditScreenSnapshot {
            mode_session_id: state.mode_session_id,
            config_path: state.config_path.clone(),
            draft: DraftConfigSnapshot {
                draft_version: state.draft_version,
                scheme_id: state.draft_config.scheme_id.clone(),
                revision: state.draft_config.revision,
                name: state.draft_config.name.clone(),
                stages: state.draft_config.stages.clone(),
                decision_rule: state.draft_config.decision_rule.clone(),
            },
            presentation: state.presentation.clone(),
        }),
        AppState::ProductionMode(state) => Screen::Production(ProductionScreenSnapshot {
            mode_session_id: state.mode_session_id,
            config_path: state.config_path.clone(),
            scheme_id: state.loaded_config.scheme_id.clone(),
            scheme_revision: state.loaded_config.revision,
            scheme_name: state.loaded_config.name.clone(),
            stages: state
                .loaded_config
                .stages
                .iter()
                .filter(|stage| stage.enabled)
                .map(|stage| ProductionStagePreview {
                    stage_id: stage.stage_id.clone(),
                    display_name: stage.display_name.clone(),
                    enabled: stage.enabled,
                    visualization: production_stage_visualization(stage),
                })
                .collect(),
            presentation: state.presentation.clone(),
        }),
    }
}

fn production_stage_visualization(
    stage: &crate::scheme::StageConfig,
) -> ProductionStageVisualization {
    match stage.operator_id.as_str() {
        "color_mean_match" => {
            ProductionStageVisualization::ColorRoi(parse_validated(&stage.parameters).roi)
        }
        "shape_template_match" => ProductionStageVisualization::ShapeSearchRoi(
            parse_validated_search_roi(&stage.parameters),
        ),
        _ => ProductionStageVisualization::None,
    }
}

const fn compose_camera_status(
    lifecycle: ApplicationLifecycle,
    projection: CameraActorProjection,
) -> CameraStatus {
    if matches!(lifecycle, ApplicationLifecycle::Starting) {
        return CameraStatus::Starting;
    }
    match projection {
        CameraActorProjection::NotStarted => CameraStatus::Starting,
        CameraActorProjection::Capturing => CameraStatus::Capturing,
        CameraActorProjection::Stopping => CameraStatus::Stopping,
        CameraActorProjection::Stopped => CameraStatus::Stopped,
    }
}

fn compose_inspection_status(
    app_state: &AppState,
    projection: &InspectionActorProjection,
) -> InspectionStatus {
    match projection {
        InspectionActorProjection::Idle => InspectionStatus::Idle,
        InspectionActorProjection::Running(metadata) => {
            compose_active_inspection(app_state, metadata, PreviousSessionActivity::Running)
        }
        InspectionActorProjection::Cancelling(metadata, reason) => compose_active_inspection(
            app_state,
            metadata,
            PreviousSessionActivity::Cancelling(*reason),
        ),
    }
}

fn compose_active_inspection(
    app_state: &AppState,
    metadata: &InspectionMetadata,
    activity: PreviousSessionActivity,
) -> InspectionStatus {
    let same_session = app_state.mode_session_id() == Some(metadata.mode_session_id());
    if !same_session {
        return InspectionStatus::BusyWithPreviousSession {
            metadata: metadata.clone(),
            activity,
        };
    }
    match activity {
        PreviousSessionActivity::Running => InspectionStatus::Running(metadata.clone()),
        PreviousSessionActivity::Cancelling(reason) => InspectionStatus::Cancelling {
            metadata: metadata.clone(),
            reason,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app_controller::state::{EditMode, Home, ProductionMode},
        domain::{
            id::{
                FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, OperatorId,
                StageId,
            },
            time::UtcTimestamp,
        },
        inspection::message::InspectionKind,
        scheme::{
            DecisionRule, InspectionSchemeConfig, OperatorRegistry, StageConfig,
            build_inspection_plan,
        },
    };

    fn metadata(mode_session_id: ModeSessionId) -> InspectionMetadata {
        InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            mode_session_id,
            InspectionKind::Production,
            FrameIdGenerator::new().next(),
            SchemeId::new("scheme").unwrap(),
            4,
            UtcTimestamp::new(1, 0).unwrap(),
        )
    }

    fn production_state() -> AppState {
        production_state_with_stages(vec![])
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

    fn stage(value: &str, enabled: bool, roi_x: &str) -> StageConfig {
        let form = crate::gui::form::ColorMeanMatchForm {
            roi_x: roi_x.into(),
            roi_y: "0".into(),
            roi_width: "0.2".into(),
            roi_height: "0.3".into(),
            target_h_deg: "0".into(),
            target_s: "0".into(),
            target_v: "0".into(),
            tolerance_h_deg: "0".into(),
            tolerance_s: "0".into(),
            tolerance_v: "0".into(),
            tolerance_edit_mode: crate::gui::tolerance::ToleranceEditMode::Detailed,
            tolerance_percent_state: crate::gui::tolerance::TolerancePercentState::Mapped(0),
            tolerance_percent_input: crate::gui::tolerance::TolerancePercentInput::mapped(0),
        };
        StageConfig {
            stage_id: StageId::new(value).unwrap(),
            display_name: format!("Stage {value}"),
            operator_id: OperatorId::new("color_mean_match").unwrap(),
            enabled,
            parameters: form.parameters().unwrap(),
        }
    }

    fn shape_stage_with_unreadable_template(value: &str, roi_x: f64) -> StageConfig {
        let f = |value| {
            crate::scheme::ParameterValue::Float64(crate::scheme::FiniteF64::new(value).unwrap())
        };
        StageConfig {
            stage_id: StageId::new(value).unwrap(),
            display_name: format!("Shape {value}"),
            operator_id: OperatorId::new("shape_template_match").unwrap(),
            enabled: true,
            parameters: crate::scheme::ParameterValue::Object(vec![
                (
                    "search_roi".into(),
                    crate::scheme::ParameterValue::Object(vec![
                        ("x".into(), f(roi_x)),
                        ("y".into(), f(0.2)),
                        ("width".into(), f(0.3)),
                        ("height".into(), f(0.4)),
                    ]),
                ),
                (
                    "template".into(),
                    crate::scheme::ParameterValue::Bool(false),
                ),
            ]),
        }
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

    #[test]
    fn running_composes_all_three_app_states() {
        for (state, expected_screen) in [
            (AppState::Home(Home), "home"),
            (edit_state(), "edit"),
            (production_state(), "production"),
        ] {
            let snapshot = compose_snapshot(
                ApplicationLifecycle::Running,
                Some(&state),
                CameraActorProjection::Capturing,
                &InspectionActorProjection::Idle,
                CommandStatus::Idle,
            );
            let actual_screen = match snapshot.screen {
                Screen::Home => "home",
                Screen::Edit(_) => "edit",
                Screen::Production(_) => "production",
                Screen::Unavailable => "unavailable",
            };
            assert_eq!(actual_screen, expected_screen);
            assert_eq!(snapshot.inspection_status, InspectionStatus::Idle);
            assert_eq!(snapshot.command_status, CommandStatus::Idle);
        }
    }

    #[test]
    fn non_running_lifecycles_force_unavailable_idle_snapshot_fields() {
        for lifecycle in [
            ApplicationLifecycle::Starting,
            ApplicationLifecycle::ShuttingDown,
            ApplicationLifecycle::Terminated,
        ] {
            let snapshot = compose_snapshot(
                lifecycle,
                None,
                CameraActorProjection::Capturing,
                &InspectionActorProjection::Idle,
                CommandStatus::Executing {
                    command_seq: crate::domain::id::CommandSeqGenerator::new().next(),
                    operation: ForegroundOperation::ReturningHome,
                },
            );
            assert!(matches!(snapshot.screen, Screen::Unavailable));
            assert_eq!(snapshot.inspection_status, InspectionStatus::Unavailable);
            assert_eq!(snapshot.command_status, CommandStatus::Idle);
        }
    }

    #[test]
    fn inspection_status_obeys_the_complete_four_rule_matrix() {
        let state = production_state();
        let current = state.mode_session_id().unwrap();
        let current_metadata = metadata(current);
        let other_sessions = ModeSessionIdGenerator::new();
        let _ = other_sessions.next();
        let other_metadata = metadata(other_sessions.next());

        assert_eq!(
            compose_inspection_status(&state, &InspectionActorProjection::Idle,),
            InspectionStatus::Idle
        );
        assert!(matches!(
            compose_inspection_status(
                &state,
                &InspectionActorProjection::Running(current_metadata.clone()),
            ),
            InspectionStatus::Running(_)
        ));
        assert!(matches!(
            compose_inspection_status(
                &state,
                &InspectionActorProjection::Cancelling(
                    current_metadata,
                    CancellationReason::Timeout,
                ),
            ),
            InspectionStatus::Cancelling { .. }
        ));
        assert!(matches!(
            compose_inspection_status(&state, &InspectionActorProjection::Running(other_metadata),),
            InspectionStatus::BusyWithPreviousSession {
                activity: PreviousSessionActivity::Running,
                ..
            }
        ));
    }

    #[test]
    fn home_preserves_previous_cancelling_activity() {
        let metadata = metadata(ModeSessionIdGenerator::new().next());
        let status = compose_inspection_status(
            &AppState::Home(Home),
            &InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome),
        );
        assert!(matches!(
            status,
            InspectionStatus::BusyWithPreviousSession {
                activity: PreviousSessionActivity::Cancelling(CancellationReason::ReturnHome),
                ..
            }
        ));
    }

    include!("snapshot_tests.rs");

    #[test]
    fn visualization_projection_is_closed_and_shape_reads_only_search_roi() {
        let color = stage("color", true, "0.1");
        let shape = shape_stage_with_unreadable_template("shape", 0.25);
        let other = StageConfig {
            stage_id: StageId::new("other").unwrap(),
            display_name: "Other".into(),
            operator_id: OperatorId::new("other_operator").unwrap(),
            enabled: true,
            parameters: crate::scheme::ParameterValue::Bool(true),
        };

        assert!(matches!(
            production_stage_visualization(&color),
            ProductionStageVisualization::ColorRoi(NormalizedRoi { x: 0.1, .. })
        ));
        assert_eq!(
            production_stage_visualization(&shape),
            ProductionStageVisualization::ShapeSearchRoi(NormalizedRoi {
                x: 0.25,
                y: 0.2,
                width: 0.3,
                height: 0.4,
            })
        );
        assert_eq!(
            production_stage_visualization(&other),
            ProductionStageVisualization::None
        );
    }

    #[test]
    fn snapshot_clone_survives_after_app_state_is_dropped() {
        let snapshot = compose_snapshot(
            ApplicationLifecycle::Running,
            Some(&production_state()),
            CameraActorProjection::Capturing,
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
        );
        let clone = snapshot.clone();
        drop(snapshot);
        assert!(matches!(clone.screen, Screen::Production(_)));
    }

    #[test]
    #[should_panic(expected = "Running lifecycle requires AppState")]
    fn running_without_app_state_is_rejected() {
        let _ = compose_snapshot(
            ApplicationLifecycle::Running,
            None,
            CameraActorProjection::Capturing,
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
        );
    }

    #[test]
    #[should_panic(expected = "AppState is only valid while lifecycle is Running")]
    fn non_running_with_app_state_is_rejected() {
        let _ = compose_snapshot(
            ApplicationLifecycle::Starting,
            Some(&AppState::Home(Home)),
            CameraActorProjection::NotStarted,
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
        );
    }
}
