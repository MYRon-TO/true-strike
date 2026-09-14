//! iced GUI that is restricted to application commands and latest-value read boundaries.

mod color_extraction;
mod color_extraction_view;
pub mod edit;
mod edit_views;
pub mod expression;
mod expression_reference_view;
mod expression_selection;
pub mod form;
mod frames;
mod interaction;
mod leave;
mod operator_editor;
mod preview_geometry;
pub mod reference_candidates;
mod refresh;
mod result_views;
mod roi;
mod shape_authoring;
mod shape_authoring_view;
mod shutdown;
mod stage_selection;
mod texts;
pub mod tolerance;
mod update;
#[cfg(test)]
mod update_tests;
mod views;

#[cfg(test)]
use frames::{fit_preview_dimensions, frame_image, resize_rgb8_to_rgba};
#[cfg(test)]
use texts::{enter_response_text, inspection_response_text};
use update::update;
use views::view;

use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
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
    widget::{button, container, image, scrollable, text, text_input},
    window,
};
use leave::LeaveState;
use result_views::ResultFlash;
use roi::RoiSelection;
use shape_authoring::ShapeAuthoringState;
use stage_selection::StageSelection;
use tokio::sync::watch;

#[cfg(test)]
use crate::scheme::DraftMutation;
use crate::{
    app_controller::{
        actor::AppControllerClient,
        message::{
            ColorExtractionSource, EnterEditModeResponse, EnterProductionModeResponse,
            EnumerateCameraDevicesResponse, ExtractColorTargetResponse,
            ExtractShapeTemplateResponse, ModifyDraftResponse, ReturnHomeResponse,
            SaveDraftResponse, ShapeExtractionSource, ShapePreprocessing, ShutdownCompleted,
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
    camera::adapter::CameraDeviceSummary,
    domain::{
        frame::Frame,
        id::{DecisionFieldId, FrameId, StageId},
    },
    frame_store::{LatestFrameReader, PreviewFrameRefresh, PreviewFrameSlot},
    inspection::{
        message::InspectionKind,
        presentation::{InspectionPresentation, InspectionPresentationOutcome},
        result::InspectionDecision,
    },
};

const REFRESH_INTERVAL: Duration = Duration::from_millis(100);
const PREVIEW_MAX_WIDTH: u32 = 960;
const PREVIEW_MAX_HEIGHT: u32 = 540;

struct Shell {
    launcher: Arc<dyn ApplicationLauncher>,
    started: Option<GuiRuntime>,
    candidate_path: Option<PathBuf>,
    camera_device_id: Option<String>,
    camera_devices: Vec<CameraDeviceSummary>,
    home_camera_state: HomeCameraState,
    home_open_target: Option<HomeOpenTarget>,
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
    preview_slot: PreviewFrameSlot,
    preview: Option<PreviewImage>,
    presentation: Option<(FrameId, image::Handle)>,
    stage_selection: StageSelection,
    roi_selection: RoiSelection,
    result_flash: ResultFlash,
    unsaved_changes: bool,
    edit_session_id: Option<crate::domain::id::ModeSessionId>,
    leave_state: Option<LeaveState>,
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum HomeCameraState {
    #[default]
    Unselected,
    Enumerating,
    Ready,
    Opening,
    Connected,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HomeOpenTarget {
    Edit,
    Production,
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
    latest_frame: LatestFrameReader,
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
            camera_device_id: None,
            camera_devices: Vec::new(),
            home_camera_state: HomeCameraState::Unselected,
            home_open_target: None,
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
            preview_slot: PreviewFrameSlot::new(),
            preview: None,
            presentation: None,
            stage_selection: StageSelection::default(),
            roi_selection: RoiSelection::default(),
            result_flash: ResultFlash::default(),
            unsaved_changes: false,
            edit_session_id: None,
            leave_state: None,
            shutdown: GuiShutdownState::Running,
            color_extraction: ColorExtractionState::default(),
            shape_authoring: ShapeAuthoringState::default(),
            shutdown_waiter_started: false,
        }
    }
}

#[cfg(test)]
impl Default for Shell {
    fn default() -> Self {
        let launcher: Arc<dyn ApplicationLauncher> = Arc::new(|| async {
            let (_snapshots_tx, snapshots) = watch::channel(AppViewSnapshot {
                lifecycle: ApplicationLifecycle::Starting,
                screen: Screen::Unavailable,
                camera_status: CameraStatus::Starting,
                inspection_status: InspectionStatus::Unavailable,
                command_status: CommandStatus::Idle,
            });
            let (_latest_frame_writer, latest_frame) = crate::frame_store::latest_frame_store();
            let editor_catalog = Arc::new(OperatorEditorCatalog::from_registry(
                &crate::scheme::OperatorRegistry::new(vec![], Duration::from_secs(1)),
            ));
            ApplicationPort {
                client: AppControllerClient::disconnected_for_test(),
                snapshots,
                latest_frame,
                editor_catalog,
                runtime: ApplicationRuntime::new(tokio::spawn(std::future::pending())),
            }
        });
        Self::new(launcher)
    }
}

#[derive(Clone)]
enum Message {
    Start,
    Started(Arc<Mutex<Option<ApplicationPort>>>),
    Refresh,
    Exit,
    WindowClose,
    ShutdownFinished(ShutdownCompleted),
    ChooseFile,
    FileChosen(Option<PathBuf>),
    EnumerateCameras,
    CamerasEnumerated(EnumerateCameraDevicesResponse),
    SelectCamera(String),
    EnterEdit,
    EnteredEdit(EnterEditModeResponse),
    EnterProduction,
    Entered(EnterProductionModeResponse),
    SelectStage(StageId),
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
    RemoveExpressionOperand { parent: Vec<usize>, index: usize },
    SetLiteralKind(expression::LiteralKind),
    EditExpressionValue(String),
    SelectExpressionStage(StageId),
    SelectExpressionField(DecisionFieldId),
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
    StartTestInspection,
    TestInspectionStarted(StartTestInspectionResponse),
    StartInspection,
    InspectionStarted(StartProductionInspectionResponse),
    ReturnHome,
    ReturnedHome(ReturnHomeResponse),
    RoiPressed(iced::Point),
    RoiMoved(iced::Point),
    RoiReleased(Option<iced::Point>),
    LeaveSave,
    LeaveDiscard,
    LeaveCancel,
}

impl fmt::Debug for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Start => "Start",
            Self::Started(_) => "Started",
            Self::Refresh => "Refresh",
            Self::Exit => "Exit",
            Self::WindowClose => "WindowClose",
            Self::ShutdownFinished(_) => "ShutdownFinished",
            Self::ChooseFile => "ChooseFile",
            Self::FileChosen(_) => "FileChosen",
            Self::EnumerateCameras => "EnumerateCameras",
            Self::CamerasEnumerated(_) => "CamerasEnumerated",
            Self::SelectCamera(_) => "SelectCamera",
            Self::EnterEdit => "EnterEdit",
            Self::EnteredEdit(_) => "EnteredEdit",
            Self::EnterProduction => "EnterProduction",
            Self::Entered(_) => "Entered",
            Self::SelectStage(_) => "SelectStage",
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
            Self::SelectExpressionStage(_) => "SelectExpressionStage",
            Self::SelectExpressionField(_) => "SelectExpressionField",
            Self::SetComparisonOperator(_) => "SetComparisonOperator",
            Self::SubmitDecisionRule => "SubmitDecisionRule",
            Self::SubmitMutation(_) => "SubmitMutation",
            Self::Modified(_) => "Modified",
            Self::ValidateDraft => "ValidateDraft",
            Self::Validated(_) => "Validated",
            Self::SaveDraft => "SaveDraft",
            Self::Saved(_) => "Saved",
            Self::StartTestInspection => "StartTestInspection",
            Self::TestInspectionStarted(_) => "TestInspectionStarted",
            Self::StartInspection => "StartInspection",
            Self::InspectionStarted(_) => "InspectionStarted",
            Self::ReturnHome => "ReturnHome",
            Self::ReturnedHome(_) => "ReturnedHome",
            Self::RoiPressed(_) => "RoiPressed",
            Self::RoiMoved(_) => "RoiMoved",
            Self::RoiReleased(_) => "RoiReleased",
            Self::LeaveSave => "LeaveSave",
            Self::LeaveDiscard => "LeaveDiscard",
            Self::LeaveCancel => "LeaveCancel",
        };
        formatter.write_str(name)
    }
}

fn subscription(_shell: &Shell) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(REFRESH_INTERVAL).map(|_| Message::Refresh),
        window::close_requests().map(|_| Message::WindowClose),
    ])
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
    .subscription(subscription)
    .exit_on_close_request(false)
    .run()
}

#[cfg(test)]
#[path = "gui_tests/mod.rs"]
mod tests;

#[cfg(test)]
fn project_test_draft(
    mut draft: crate::app_controller::snapshot::DraftConfigSnapshot,
) -> crate::app_controller::snapshot::DraftConfigSnapshot {
    let registry = crate::adapters::presentation::builtin_registry();
    draft.editors = draft
        .stages
        .iter()
        .map(|stage| (stage.stage_id.clone(), registry.editor_values(stage)))
        .collect();
    draft
}
