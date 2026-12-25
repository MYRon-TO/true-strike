//! iced GUI that is restricted to application commands and latest-value read boundaries.

mod channels;
mod color_extraction;
mod color_extraction_view;
pub mod edit;
mod edit_views;
pub mod expression;
mod expression_reference_view;
mod expression_selection;
pub mod form;
mod frames;
mod inspection_request;
mod interaction;
mod layout;
mod leave;
mod observation;
mod operator_editor;
mod preview_geometry;
pub mod reference_candidates;
mod refresh;
mod result_views;
mod roi;
mod shape_authoring;
mod shape_authoring_view;
mod shutdown;
mod stage_panel;
mod stage_selection;
mod style;
mod texts;
pub mod tolerance;
mod update;
#[cfg(any(test, feature = "test-support"))]
mod update_tests;
mod views;
mod workspace;

#[cfg(any(test, feature = "test-support"))]
pub use update_tests::{
    app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice,
    begin_new_shape_resets_stale_existing_values_once_to_production_defaults,
    cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure,
    cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore,
    cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance,
    color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id,
    confirm_shape_candidate_message_dispatches_exactly_one_mutation_task,
    existing_shape_roi_messages_dispatch_to_local_form_without_mutation,
    new_color_candidate_is_applied_only_to_the_insert_form,
    new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything,
};

#[cfg(test)]
use frames::{fit_preview_dimensions, frame_image, resize_rgb8_to_rgba};
#[cfg(test)]
use texts::{enter_response_text, inspection_response_text};
use update::update as update_message;
use views::view;

use std::{
    collections::BTreeMap,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use color_extraction::ColorExtractionState;
use edit::{
    EditError, EditFormState, ErrorTarget, ModifyObservation, ModifyOutcome, StageErrorArea,
};
use expression::{DecisionRuleForm, ExpressionNodeForm, ExpressionNodeKind};
use form::{ColorField, ColorMeanMatchForm};
use form::{ShapeField, ShapeTemplateMatchForm};
use frames::PreviewImage;
use iced::{
    Element, Length, Subscription, Task,
    widget::{container, image, text, text_input},
    window,
};
use leave::LeaveState;
use result_views::Feedback;
use roi::RoiSelection;
use shape_authoring::ShapeAuthoringState;
use stage_selection::StageSelection;
use tokio::sync::watch;

#[cfg(any(test, feature = "test-support"))]
use crate::scheme::DraftMutation;
use crate::{
    app_controller::{
        actor::AppControllerClient,
        binding::ChannelAssignment,
        message::{
            BeginPairingResponse, CancelPairingResponse, ChannelSummary, ColorExtractionSource,
            EnterEditModeResponse, EnterProductionModeResponse, ExtractColorTargetResponse,
            ExtractShapeTemplateResponse, InspectionScope, ListSchemeChannelsResponse,
            ModifyDraftResponse, PairingId, PairingSource, ReturnHomeResponse, SaveDraftResponse,
            ShapeExtractionSource, ShapePreprocessing, ShutdownCompleted,
            StartProductionInspectionResponse, StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::{
            AppViewSnapshot, CameraStatus, CommandStatus, EditScreenSnapshot, InspectionStatus,
            Screen,
        },
        state::ApplicationLifecycle,
    },
    application::{
        editing::{EditRequest, EditorValues, OperatorEditorCatalog},
        runtime::{ApplicationLauncher, ApplicationPort, ApplicationRuntime},
    },
    camera::{adapter::CameraDeviceSummary, message::CameraActorProjection},
    domain::{
        frame::Frame,
        id::{ChannelId, DecisionFieldId, FrameId, InspectionId, StageId},
    },
    frame_store::{ChannelFrameReader, PreviewFrameRefresh, PreviewFrameSlot},
    inspection::{
        message::InspectionKind,
        presentation::{InspectionPresentation, InspectionPresentationOutcome},
        result::InspectionDecision,
    },
};

const REFRESH_INTERVAL: Duration = Duration::from_millis(100);
const TOAST_DURATION: Duration = Duration::from_secs(3);
const PREVIEW_MAX_WIDTH: u32 = 960;
const PREVIEW_MAX_HEIGHT: u32 = 540;

struct Shell {
    launcher: Arc<dyn ApplicationLauncher>,
    started: Option<GuiRuntime>,
    candidate_path: Option<PathBuf>,
    first_channel_id: String,
    first_channel_name: String,
    home_channels: Vec<ChannelSummary>,
    devices: DeviceChoices,
    home_request: Option<HomeRequest>,
    edit_channel: Option<ChannelId>,
    channel_form: channels::ChannelForm,
    workspace: workspace::State,
    dialog_open: bool,
    command_in_flight: bool,
    modify_observation: Option<ModifyObservation>,
    edit_form: Option<EditFormState>,
    edit_error: Option<EditError>,
    insert_form: ColorMeanMatchForm,
    insert_display_name: String,
    new_stage_editor: Option<operator_editor::OperatorEditorKind>,
    selected_new_operator: Option<crate::domain::id::OperatorId>,
    pending_insert_stage_id: Option<StageId>,
    shape_form: ShapeTemplateMatchForm,
    shape_display_name: String,
    shape_form_provenance: Option<ShapeFormProvenance>,
    selected_expression_path: Vec<usize>,
    notice: Option<String>,
    notice_expires_at: Option<Instant>,
    previews: BTreeMap<ChannelId, frames::LivePreview>,
    production_stages: BTreeMap<ChannelId, StageId>,
    presentation: Option<frames::PinnedImage>,
    inspection_request: Option<inspection_request::Request>,
    request_sequence: u64,
    stage_selection: StageSelection,
    roi_selection: RoiSelection,
    feedback: Feedback,
    unsaved_changes: bool,
    edit_session_id: Option<crate::domain::id::ModeSessionId>,
    leave_state: Option<LeaveState>,
    leave_save_error: Option<String>,
    shutdown: GuiShutdownState,
    color_extraction: ColorExtractionState,
    shape_authoring: ShapeAuthoringState,
    shutdown_waiter_started: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ShapeFormProvenance {
    mode_session_id: crate::domain::id::ModeSessionId,
    stage_id: StageId,
    draft_version: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HomeRequest {
    Channels,
    Enumerate,
    Edit,
    Production,
}

#[derive(Default)]
struct DeviceChoices {
    pairing: Option<PairingId>,
    generation: u64,
    available: Vec<CameraDeviceSummary>,
    selected: BTreeMap<ChannelId, String>,
}

impl DeviceChoices {
    fn reset(&mut self) {
        self.pairing = None;
        self.generation += 1;
        self.available.clear();
        self.selected.clear();
    }

    fn bindings(&self, channels: &[ChannelSummary]) -> Option<Vec<ChannelAssignment>> {
        if channels.is_empty() {
            return None;
        }
        channels
            .iter()
            .map(|channel| {
                Some(ChannelAssignment {
                    channel_id: channel.channel_id.clone(),
                    device_id: Some(self.selected.get(&channel.channel_id)?.clone()),
                })
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum GuiShutdownState {
    #[default]
    Running,
    Waiting,
    Completed,
}

struct GuiRuntime {
    client: AppControllerClient,
    snapshots: watch::Receiver<AppViewSnapshot>,
    latest_frame: ChannelFrameReader,
    _editor_catalog: Arc<OperatorEditorCatalog>,
    snapshot: AppViewSnapshot,
    _runtime: ApplicationRuntime,
}

impl Shell {
    fn new(launcher: Arc<dyn ApplicationLauncher>) -> Self {
        Self {
            launcher,
            started: None,
            candidate_path: None,
            first_channel_id: "main".into(),
            first_channel_name: "主视图".into(),
            home_channels: Vec::new(),
            devices: DeviceChoices::default(),
            home_request: None,
            edit_channel: None,
            channel_form: Default::default(),
            workspace: Default::default(),
            dialog_open: false,
            command_in_flight: false,
            modify_observation: None,
            edit_form: None,
            edit_error: None,
            insert_form: ColorMeanMatchForm::default(),
            insert_display_name: operator_editor::OperatorEditorKind::ColorMeanMatch
                .default_display_name()
                .into(),
            new_stage_editor: None,
            selected_new_operator: None,
            pending_insert_stage_id: None,
            shape_form: ShapeTemplateMatchForm::default(),
            shape_display_name: "轮廓阶段".into(),
            shape_form_provenance: None,
            selected_expression_path: vec![],
            notice: None,
            notice_expires_at: None,
            previews: BTreeMap::new(),
            production_stages: BTreeMap::new(),
            presentation: None,
            inspection_request: None,
            request_sequence: 0,
            stage_selection: StageSelection::default(),
            roi_selection: RoiSelection::default(),
            feedback: Feedback::default(),
            unsaved_changes: false,
            edit_session_id: None,
            leave_state: None,
            leave_save_error: None,
            shutdown: GuiShutdownState::Running,
            color_extraction: ColorExtractionState::default(),
            shape_authoring: ShapeAuthoringState::default(),
            shutdown_waiter_started: false,
        }
    }

    fn edit_preview(&self) -> Option<&frames::LivePreview> {
        self.previews.get(self.edit_channel.as_ref()?)
    }

    fn clear_images(&mut self) {
        self.edit_channel = None;
        self.channel_form = Default::default();
        self.previews.clear();
        self.production_stages.clear();
        self.inspection_request = None;
        self.presentation = None;
        self.workspace.test_image = None;
        self.workspace.source = observation::Source::Live;
        self.feedback = Feedback::default();
        self.roi_selection.cancel();
    }

    fn reconcile_notice(&mut self, previous: Option<&str>, now: Instant) {
        if self.notice.as_deref() != previous {
            self.notice_expires_at = self.notice.as_ref().map(|_| now + TOAST_DURATION);
        } else if self
            .notice_expires_at
            .is_some_and(|deadline| now >= deadline)
        {
            self.notice = None;
            self.notice_expires_at = None;
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Default for Shell {
    fn default() -> Self {
        let launcher: Arc<dyn ApplicationLauncher> =
            Arc::new(|| async { crate::application::runtime::fake_application_port() });
        Self::new(launcher)
    }
}

#[derive(Clone)]
enum Message {
    EditReply(crate::domain::id::ModeSessionId, Box<Message>),
    AuthoringReply(update::candidate::Request, Box<Message>),
    Workspace(workspace::Action),
    Layout(layout::Message),
    Start,
    Started(Arc<Mutex<Option<ApplicationPort>>>),
    Refresh,
    Exit,
    WindowClose,
    ShutdownFinished(ShutdownCompleted),
    ChooseFile,
    FileChosen(Option<PathBuf>),
    CreateFile,
    FileCreated(Option<Result<PathBuf, String>>),
    FirstChannelId(String),
    FirstChannelName(String),
    ListChannels,
    ChannelsListed(u64, ListSchemeChannelsResponse),
    SelectProductionStage(ChannelId, StageId),
    SelectResult(InspectionId, ChannelId),
    Feedback(result_views::Action),
    EnumerateCameras,
    CamerasEnumerated(u64, BeginPairingResponse),
    PairingCancelled(PairingId, Box<Message>, CancelPairingResponse),
    SelectCamera(u64, ChannelId, String),
    EnterEdit,
    EnteredEdit(u64, EnterEditModeResponse),
    EnterProduction,
    Entered(u64, EnterProductionModeResponse),
    SelectStage(StageId),
    Channel(channels::Action),
    EditName(String),
    SubmitName,
    EditStageDisplayName(String),
    SubmitStageDisplayName,
    EditStageField(usize, ColorField, String),
    EditInsertDisplayName(String),
    EditInsertField(ColorField, String),
    SetStageToleranceMode(usize, tolerance::ToleranceEditMode),
    SetStageTolerancePercent(usize, u8),
    EditStageTolerancePercent(usize, String),
    SetInsertToleranceMode(tolerance::ToleranceEditMode),
    SetInsertTolerancePercent(u8),
    EditInsertTolerancePercent(String),
    SelectNewOperator(crate::domain::id::OperatorId),
    AddSelectedOperator,
    CancelNewStage,
    InsertStage,
    RemoveStage(usize),
    MoveStageUp(usize),
    MoveStageDown(usize),
    ToggleStage(usize),
    SubmitStageParameters(usize),
    SetDecisionRule(DecisionRuleForm),
    SelectExpressionNode(Vec<usize>),
    ReplaceExpressionNode(ExpressionNodeKind),
    AddExpressionOperand(Vec<usize>),
    RemoveExpressionOperand {
        parent: Vec<usize>,
        index: usize,
    },
    SetLiteralKind(expression::LiteralKind),
    EditExpressionValue(String),
    SelectExpressionChannel(ChannelId),
    SelectExpressionStage(StageId),
    SelectExpressionField(StageId, DecisionFieldId),
    SetComparisonOperator(crate::scheme::ComparisonOperator),
    SubmitDecisionRule,
    ExtractColorTarget,
    ExtractNewColorTarget,
    ColorTargetExtracted(ExtractColorTargetResponse),
    NewColorTargetConfirmed(crate::application::editing::ConfirmColorFormResponse),
    CancelColorTarget,
    ConfirmColorTarget,
    EditShapeField(ShapeField, String),
    SetShapeToleranceMode(tolerance::ToleranceEditMode),
    SetShapeTolerancePercent(u8),
    EditShapeTolerancePercent(String),
    EditShapeDisplayName(String),
    ExtractNewShape,
    ExtractExistingShape,
    ShapeExtracted(u64, ExtractShapeTemplateResponse),
    CancelShapeAuthoring,
    ConfirmShapeCandidate,
    SubmitShapeParameters,
    SubmitMutation(EditRequest),
    Modified(ModifyDraftResponse),
    ValidateDraft,
    Validated(ValidateDraftResponse),
    SaveDraft,
    Saved(SaveDraftResponse),
    StartTestInspection(InspectionScope),
    TestInspectionStarted(inspection_request::RequestKey, StartTestInspectionResponse),
    StartInspection,
    InspectionStarted(
        inspection_request::RequestKey,
        StartProductionInspectionResponse,
    ),
    ReturnHome,
    ReturnedHome(ReturnHomeResponse),
    RoiPressed(iced::Point, iced::Rectangle),
    RoiMoved(iced::Point),
    RoiReleased(Option<iced::Point>),
    LeaveSave,
    LeaveDiscard,
    LeaveCancel,
}

impl fmt::Debug for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::EditReply(..) => "EditReply",
            Self::AuthoringReply(..) => "AuthoringReply",
            Self::Workspace(_) => "Workspace",
            Self::Layout(_) => "Layout",
            Self::Start => "Start",
            Self::Started(_) => "Started",
            Self::Refresh => "Refresh",
            Self::Exit => "Exit",
            Self::WindowClose => "WindowClose",
            Self::ShutdownFinished(_) => "ShutdownFinished",
            Self::ChooseFile => "ChooseFile",
            Self::FileChosen(_) => "FileChosen",
            Self::CreateFile => "CreateFile",
            Self::FileCreated(_) => "FileCreated",
            Self::FirstChannelId(_) => "FirstChannelId",
            Self::FirstChannelName(_) => "FirstChannelName",
            Self::ListChannels => "ListChannels",
            Self::ChannelsListed(..) => "ChannelsListed",
            Self::SelectProductionStage(..) => "SelectProductionStage",
            Self::SelectResult(..) => "SelectResult",
            Self::Feedback(_) => "Feedback",
            Self::EnumerateCameras => "EnumerateCameras",
            Self::CamerasEnumerated(..) => "CamerasEnumerated",
            Self::PairingCancelled(..) => "PairingCancelled",
            Self::SelectCamera(..) => "SelectCamera",
            Self::EnterEdit => "EnterEdit",
            Self::EnteredEdit(..) => "EnteredEdit",
            Self::EnterProduction => "EnterProduction",
            Self::Entered(..) => "Entered",
            Self::SelectStage(_) => "SelectStage",
            Self::Channel(_) => "Channel",
            Self::EditName(_) => "EditName",
            Self::SubmitName => "SubmitName",
            Self::EditStageDisplayName(_) => "EditStageDisplayName",
            Self::SubmitStageDisplayName => "SubmitStageDisplayName",
            Self::EditStageField(..) => "EditStageField",
            Self::EditInsertDisplayName(_) => "EditInsertDisplayName",
            Self::EditInsertField(..) => "EditInsertField",
            Self::SetStageToleranceMode(..) => "SetStageToleranceMode",
            Self::SetStageTolerancePercent(..) => "SetStageTolerancePercent",
            Self::EditStageTolerancePercent(..) => "EditStageTolerancePercent",
            Self::SetInsertToleranceMode(_) => "SetInsertToleranceMode",
            Self::SetInsertTolerancePercent(_) => "SetInsertTolerancePercent",
            Self::EditInsertTolerancePercent(_) => "EditInsertTolerancePercent",
            Self::SelectNewOperator(_) => "SelectNewOperator",
            Self::AddSelectedOperator => "AddSelectedOperator",
            Self::CancelNewStage => "CancelNewStage",
            Self::InsertStage => "InsertStage",
            Self::RemoveStage(_) => "RemoveStage",
            Self::MoveStageUp(_) => "MoveStageUp",
            Self::MoveStageDown(_) => "MoveStageDown",
            Self::ExtractColorTarget => "ExtractColorTarget",
            Self::ExtractNewColorTarget => "ExtractNewColorTarget",
            Self::ColorTargetExtracted(_) => "ColorTargetExtracted",
            Self::CancelColorTarget => "CancelColorTarget",
            Self::NewColorTargetConfirmed(_) => "NewColorTargetConfirmed",
            Self::ConfirmColorTarget => "ConfirmColorTarget",
            Self::EditShapeField(..) => "EditShapeField",
            Self::SetShapeToleranceMode(_) => "SetShapeToleranceMode",
            Self::SetShapeTolerancePercent(_) => "SetShapeTolerancePercent",
            Self::EditShapeTolerancePercent(_) => "EditShapeTolerancePercent",
            Self::EditShapeDisplayName(_) => "EditShapeDisplayName",
            Self::ExtractNewShape => "ExtractNewShape",
            Self::ExtractExistingShape => "ExtractExistingShape",
            Self::ShapeExtracted(..) => "ShapeExtracted",
            Self::CancelShapeAuthoring => "CancelShapeAuthoring",
            Self::ConfirmShapeCandidate => "ConfirmShapeCandidate",
            Self::SubmitShapeParameters => "SubmitShapeParameters",
            Self::ToggleStage(_) => "ToggleStage",
            Self::SubmitStageParameters(_) => "SubmitStageParameters",
            Self::SetDecisionRule(_) => "SetDecisionRule",
            Self::SelectExpressionNode(_) => "SelectExpressionNode",
            Self::ReplaceExpressionNode(_) => "ReplaceExpressionNode",
            Self::AddExpressionOperand(_) => "AddExpressionOperand",
            Self::RemoveExpressionOperand { .. } => "RemoveExpressionOperand",
            Self::SetLiteralKind(_) => "SetLiteralKind",
            Self::EditExpressionValue(_) => "EditExpressionValue",
            Self::SelectExpressionChannel(_) => "SelectExpressionChannel",
            Self::SelectExpressionStage(_) => "SelectExpressionStage",
            Self::SelectExpressionField(..) => "SelectExpressionField",
            Self::SetComparisonOperator(_) => "SetComparisonOperator",
            Self::SubmitDecisionRule => "SubmitDecisionRule",
            Self::SubmitMutation(_) => "SubmitMutation",
            Self::Modified(_) => "Modified",
            Self::ValidateDraft => "ValidateDraft",
            Self::Validated(_) => "Validated",
            Self::SaveDraft => "SaveDraft",
            Self::Saved(_) => "Saved",
            Self::StartTestInspection(_) => "StartTestInspection",
            Self::TestInspectionStarted(..) => "TestInspectionStarted",
            Self::StartInspection => "StartInspection",
            Self::InspectionStarted(..) => "InspectionStarted",
            Self::ReturnHome => "ReturnHome",
            Self::ReturnedHome(_) => "ReturnedHome",
            Self::RoiPressed(..) => "RoiPressed",
            Self::RoiMoved(_) => "RoiMoved",
            Self::RoiReleased(_) => "RoiReleased",
            Self::LeaveSave => "LeaveSave",
            Self::LeaveDiscard => "LeaveDiscard",
            Self::LeaveCancel => "LeaveCancel",
        };
        formatter.write_str(name)
    }
}

fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    let previous_notice = shell.notice.clone();
    let task = update_message(shell, message);
    shell.reconcile_notice(previous_notice.as_deref(), Instant::now());
    task
}

fn production_shortcut(key: &iced::keyboard::Key, repeat: bool) -> Option<Message> {
    (!repeat
        && matches!(
            key,
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Space)
        ))
    .then_some(Message::StartInspection)
}

fn production_key_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, repeat, .. }) => {
            production_shortcut(&key, repeat)
        }
        _ => None,
    }
}

fn subscription(shell: &Shell) -> Subscription<Message> {
    let mut subscriptions = vec![
        iced::time::every(REFRESH_INTERVAL).map(|_| Message::Refresh),
        window::close_requests().map(|_| Message::WindowClose),
    ];
    let production_is_interactive = shell.leave_state.is_none()
        && !shell.command_in_flight
        && matches!(shell.shutdown, GuiShutdownState::Running)
        && shell
            .started
            .as_ref()
            .is_some_and(|runtime| matches!(&runtime.snapshot.screen, Screen::Production(_)));
    if production_is_interactive {
        subscriptions.push(iced::event::listen_with(production_key_event));
    }
    Subscription::batch(subscriptions)
}

/// Starts iced; production components are created asynchronously by the first iced task.
pub fn run(launcher: Arc<dyn ApplicationLauncher>) -> iced::Result {
    iced::application(
        move || {
            (
                Shell::new(Arc::clone(&launcher)),
                Task::done(Message::Start),
            )
        },
        update,
        view,
    )
    .title("True Strike")
    .theme(style::theme())
    .style(|_shell, _theme| style::window_style())
    .subscription(subscription)
    .exit_on_close_request(false)
    .run()
}

#[cfg(test)]
#[path = "gui_tests/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
fn main_channel() -> ChannelId {
    ChannelId::new("main").unwrap()
}

#[cfg(any(test, feature = "test-support"))]
fn test_channels(stages: Vec<crate::scheme::StageConfig>) -> Vec<crate::scheme::ChannelConfig> {
    vec![crate::scheme::ChannelConfig {
        channel_id: main_channel(),
        display_name: "Main".into(),
        stages,
    }]
}

#[cfg(any(test, feature = "test-support"))]
fn project_test_draft(
    mut draft: crate::app_controller::snapshot::DraftConfigSnapshot,
) -> crate::app_controller::snapshot::DraftConfigSnapshot {
    use crate::application::editing::{
        ColorEditorValues, EditorValues, ShapeEditorValues, ShapeTemplateSummary,
    };

    draft.editors = draft
        .channels.iter().flat_map(|channel|&channel.stages)
        .map(|stage| {
            let values = if stage.operator_id.as_str()
                == crate::builtin_operators::color_mean_match::OPERATOR_ID
            {
                let parsed = crate::builtin_operators::color_mean_match::parse_validated(
                    &stage.parameters,
                );
                EditorValues::Color(ColorEditorValues {
                    roi: parsed.roi,
                    target_h_deg: parsed.target.h_deg,
                    target_s: parsed.target.s,
                    target_v: parsed.target.v,
                    tolerance_h_deg: parsed.tolerance.h_deg,
                    tolerance_s: parsed.tolerance.s,
                    tolerance_v: parsed.tolerance.v,
                })
            } else if let Ok(parsed) = crate::builtin_operators::shape_template_match::authoring::parse_authoring_parameters(&stage.parameters) {
                let matches = parsed.match_parameters;
                EditorValues::Shape(
                    ShapeEditorValues {
                        search_roi: parsed.search_roi,
                        low_threshold: parsed.thresholds.low,
                        high_threshold: parsed.thresholds.high,
                        maximum_translation_x_px: matches.maximum_translation_x_px,
                        maximum_translation_y_px: matches.maximum_translation_y_px,
                        maximum_rotation_deg: matches.maximum_rotation_deg,
                        maximum_match_distance: matches.maximum_match_distance,
                        minimum_edge_coverage: matches.minimum_edge_coverage,
                        maximum_missing_ratio: matches.maximum_missing_ratio,
                    },
                    ShapeTemplateSummary {
                        canonical_width: parsed.template.canonical_width(),
                        canonical_height: parsed.template.canonical_height(),
                        edge_count: parsed.template.element_count(),
                    },
                )
            } else {
                EditorValues::Unsupported
            };
            (stage.stage_id.clone(), values)
        })
        .collect();
    draft
}
