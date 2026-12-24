//! Owned, immutable GUI snapshot values and their side-effect-free composition.

use std::{path::PathBuf, sync::Arc};

use crate::application::presentation::OperatorPresentationRegistry;
pub use crate::application::presentation::ProductionStageVisualization;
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
    BeginningPairing,
    StartingDevicePreview,
    StoppingDevicePreview,
    CancellingPairing,
    ListingSchemeChannels,
    OpeningCamera,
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
pub struct InspectionSource {
    pub channels: Vec<super::message::ChannelSummary>,
    pub draft_content_id: Option<DraftContentId>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DraftContentId(u64);

impl DraftContentId {
    pub(super) fn advance(&mut self) {
        self.0 = self.0.checked_add(1).expect("draft content id exhausted");
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcceptedInspectionStatus {
    Accepted,
    Completed,
    Failed,
    TimedOut,
}

#[derive(Clone, Debug)]
pub struct AcceptedInspectionView {
    pub metadata: InspectionMetadata,
    pub source: InspectionSource,
    pub status: AcceptedInspectionStatus,
}

#[derive(Clone, Debug)]
pub struct ProductionScreenSnapshot {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub scheme_id: SchemeId,
    pub scheme_revision: u64,
    pub scheme_name: String,
    pub channels: Vec<ProductionChannelPreview>,
    pub latest_accepted: Option<AcceptedInspectionView>,
    pub presentation_source: Option<InspectionSource>,
    pub presentation: Option<Arc<InspectionPresentation>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProductionChannelPreview {
    pub channel_id: crate::domain::id::ChannelId,
    pub display_name: String,
    pub stages: Vec<ProductionStagePreview>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProductionStagePreview {
    pub stage_id: StageId,
    pub display_name: String,
    pub enabled: bool,
    pub visualization: ProductionStageVisualization,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DraftConfigSnapshot {
    pub draft_version: u64,
    pub draft_content_id: DraftContentId,
    pub scheme_id: SchemeId,
    pub revision: u64,
    pub name: String,
    pub channels: Vec<crate::scheme::ChannelConfig>,
    pub editors: std::collections::BTreeMap<StageId, crate::application::editing::EditorValues>,
    pub decision_rule: crate::scheme::DecisionRule,
}

#[derive(Clone, Debug)]
pub struct EditScreenSnapshot {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub draft: DraftConfigSnapshot,
    pub latest_accepted: Option<AcceptedInspectionView>,
    pub presentation_source: Option<InspectionSource>,
    pub presentation: Option<Arc<InspectionPresentation>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CameraSessionStatus {
    pub device_id: String,
    pub capture_id: crate::domain::id::CaptureId,
    pub actor: CameraActorProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewStatus {
    pub capture_id: crate::domain::id::CaptureId,
    pub actor: CameraActorProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairingStatus {
    pub pairing_id: crate::domain::id::PairingId,
    pub previews: std::collections::HashMap<String, PreviewStatus>,
}

pub type CameraStatus =
    std::collections::HashMap<crate::domain::id::ChannelId, CameraSessionStatus>;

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
    pub pairing_status: Option<PairingStatus>,
    pub inspection_status: InspectionStatus,
    pub command_status: CommandStatus,
}

#[must_use]
pub fn compose_snapshot(
    lifecycle: ApplicationLifecycle,
    app_state: Option<&AppState>,
    camera_projection: CameraStatus,
    inspection_projection: &InspectionActorProjection,
    command_status: CommandStatus,
    presentation_registry: &OperatorPresentationRegistry,
) -> AppViewSnapshot {
    let running_state = match (lifecycle, app_state) {
        (ApplicationLifecycle::Running, Some(state)) => Some(state),
        (ApplicationLifecycle::Running, None) => panic!("Running lifecycle requires AppState"),
        (_, None) => None,
        (_, Some(_)) => panic!("AppState is only valid while lifecycle is Running"),
    };
    AppViewSnapshot {
        lifecycle,
        screen: running_state.map_or(Screen::Unavailable, |state| {
            compose_screen(state, presentation_registry)
        }),
        camera_status: camera_projection,
        pairing_status: None,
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

fn compose_screen(
    app_state: &AppState,
    presentation_registry: &OperatorPresentationRegistry,
) -> Screen {
    match app_state {
        AppState::Home(_) => Screen::Home,
        AppState::EditMode(state) => Screen::Edit(EditScreenSnapshot {
            mode_session_id: state.mode_session_id,
            config_path: state.config_path.clone(),
            draft: DraftConfigSnapshot {
                draft_version: state.draft_version,
                draft_content_id: state.draft_content_id,
                scheme_id: state.draft_config.scheme_id.clone(),
                revision: state.draft_config.revision,
                name: state.draft_config.name.clone(),
                channels: state.draft_config.channels.clone(),
                editors: state
                    .draft_config
                    .channels
                    .iter()
                    .flat_map(|channel| &channel.stages)
                    .map(|stage| {
                        (
                            stage.stage_id.clone(),
                            presentation_registry.editor_values(stage),
                        )
                    })
                    .collect(),
                decision_rule: state.draft_config.decision_rule.clone(),
            },
            latest_accepted: state.feedback.latest_accepted.clone(),
            presentation_source: state.feedback.presentation_source.clone(),
            presentation: state.feedback.presentation.clone(),
        }),
        AppState::ProductionMode(state) => Screen::Production(ProductionScreenSnapshot {
            mode_session_id: state.mode_session_id,
            config_path: state.config_path.clone(),
            scheme_id: state.loaded_config.scheme_id.clone(),
            scheme_revision: state.loaded_config.revision,
            scheme_name: state.loaded_config.name.clone(),
            channels: state
                .loaded_config
                .channels
                .iter()
                .map(|channel| ProductionChannelPreview {
                    channel_id: channel.channel_id.clone(),
                    display_name: channel.display_name.clone(),
                    stages: channel
                        .stages
                        .iter()
                        .filter(|stage| stage.enabled)
                        .map(|stage| ProductionStagePreview {
                            stage_id: stage.stage_id.clone(),
                            display_name: stage.display_name.clone(),
                            enabled: stage.enabled,
                            visualization: presentation_registry.project(stage),
                        })
                        .collect(),
                })
                .collect(),
            latest_accepted: state.feedback.latest_accepted.clone(),
            presentation_source: state.feedback.presentation_source.clone(),
            presentation: state.feedback.presentation.clone(),
        }),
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
            id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator},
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
            crate::inspection::message::InspectionScope::Workpiece,
            [(
                crate::domain::id::ChannelId::new("main").unwrap(),
                FrameIdGenerator::new().next(),
            )]
            .into(),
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
            channels: vec![crate::scheme::ChannelConfig {
                channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
                display_name: "Main".into(),
                stages,
            }],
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
            feedback: Default::default(),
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
                channels: vec![crate::scheme::ChannelConfig {
                    channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
                    display_name: "Main".into(),
                    stages: vec![],
                }],
                decision_rule: DecisionRule::AlwaysPass,
            },
            draft_version: 3,
            draft_content_id: Default::default(),
            feedback: Default::default(),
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
                CameraStatus::new(),
                &InspectionActorProjection::Idle,
                CommandStatus::Idle,
                &OperatorPresentationRegistry::default(),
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
                CameraStatus::new(),
                &InspectionActorProjection::Idle,
                CommandStatus::Executing {
                    command_seq: crate::domain::id::CommandSeqGenerator::new().next(),
                    operation: ForegroundOperation::ReturningHome,
                },
                &OperatorPresentationRegistry::default(),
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

    #[test]
    fn snapshot_clone_survives_after_app_state_is_dropped() {
        let snapshot = compose_snapshot(
            ApplicationLifecycle::Running,
            Some(&production_state()),
            CameraStatus::new(),
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
            &OperatorPresentationRegistry::default(),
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
            CameraStatus::new(),
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
            &OperatorPresentationRegistry::default(),
        );
    }

    #[test]
    #[should_panic(expected = "AppState is only valid while lifecycle is Running")]
    fn non_running_with_app_state_is_rejected() {
        let _ = compose_snapshot(
            ApplicationLifecycle::Starting,
            Some(&AppState::Home(Home)),
            CameraStatus::new(),
            &InspectionActorProjection::Idle,
            CommandStatus::Idle,
            &OperatorPresentationRegistry::default(),
        );
    }
}
