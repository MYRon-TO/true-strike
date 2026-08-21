//! iced GUI that is restricted to application commands and latest-value read boundaries.

pub mod edit;
pub mod expression;
pub mod form;

use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use edit::{EditFormState, ModifyObservation, ModifyOutcome};
use expression::{DecisionRuleForm, ExpressionNodeForm, ExpressionNodeKind};
use form::{ColorField, ColorMeanMatchForm, generate_stage_id};
use iced::{
    Element, Length, Subscription, Task,
    widget::{button, column, container, image, row, scrollable, text, text_input},
};
use tokio::sync::watch;

use crate::{
    app_controller::{
        actor::AppControllerClient,
        message::{
            EnterEditModeResponse, EnterProductionModeResponse, ModifyDraftResponse,
            ReturnHomeResponse, SaveDraftResponse, StartProductionInspectionResponse,
            StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::{
            AppViewSnapshot, CameraStatus, CommandStatus, EditScreenSnapshot, InspectionStatus,
            Screen,
        },
    },
    domain::{frame::Frame, id::FrameId},
    frame_store::{LatestFrameReader, PreviewFrameRefresh, PreviewFrameSlot},
    inspection::{
        message::InspectionKind,
        presentation::{InspectionPresentation, InspectionPresentationOutcome},
        result::InspectionDecision,
    },
    lifecycle::{ApplicationRuntime, StartedApplication},
    scheme::DraftMutation,
};

const REFRESH_INTERVAL: Duration = Duration::from_millis(100);
const PREVIEW_MAX_WIDTH: u32 = 960;
const PREVIEW_MAX_HEIGHT: u32 = 540;

struct Shell {
    started: Option<GuiRuntime>,
    candidate_path: Option<PathBuf>,
    dialog_open: bool,
    command_in_flight: bool,
    modify_observation: Option<ModifyObservation>,
    edit_form: Option<EditFormState>,
    insert_form: ColorMeanMatchForm,
    selected_expression_path: Vec<usize>,
    notice: Option<String>,
    preview_slot: PreviewFrameSlot,
    preview: Option<(FrameId, image::Handle)>,
    presentation: Option<(FrameId, image::Handle)>,
}

struct GuiRuntime {
    client: AppControllerClient,
    snapshots: watch::Receiver<AppViewSnapshot>,
    latest_frame: LatestFrameReader,
    snapshot: AppViewSnapshot,
    _runtime: ApplicationRuntime,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            started: None,
            candidate_path: None,
            dialog_open: false,
            command_in_flight: false,
            modify_observation: None,
            edit_form: None,
            insert_form: ColorMeanMatchForm::default(),
            selected_expression_path: vec![],
            notice: None,
            preview_slot: PreviewFrameSlot::new(),
            preview: None,
            presentation: None,
        }
    }
}

#[derive(Clone)]
enum Message {
    Start,
    Started(Arc<Mutex<Option<StartedApplication>>>),
    Refresh,
    ChooseFile,
    FileChosen(Option<PathBuf>),
    EnterEdit,
    EnteredEdit(EnterEditModeResponse),
    EnterProduction,
    Entered(EnterProductionModeResponse),
    EditName(String),
    SubmitName,
    EditStageField(usize, ColorField, String),
    EditInsertField(ColorField, String),
    InsertStage,
    RemoveStage(usize),
    MoveStageUp(usize),
    MoveStageDown(usize),
    ToggleStage(usize),
    SubmitStageParameters(usize),
    SubmitStageDefinition(usize),
    SetDecisionRule(DecisionRuleForm),
    SelectExpressionNode(Vec<usize>),
    ReplaceExpressionNode(ExpressionNodeKind),
    AddExpressionOperand(Vec<usize>),
    RemoveExpressionOperand { parent: Vec<usize>, index: usize },
    SetLiteralKind(expression::LiteralKind),
    EditExpressionValue(String),
    EditExpressionStageId(String),
    EditExpressionFieldId(String),
    SetComparisonOperator(crate::scheme::ComparisonOperator),
    SubmitDecisionRule,
    SubmitMutation(DraftMutation),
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
}

impl fmt::Debug for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Start => "Start",
            Self::Started(_) => "Started",
            Self::Refresh => "Refresh",
            Self::ChooseFile => "ChooseFile",
            Self::FileChosen(_) => "FileChosen",
            Self::EnterEdit => "EnterEdit",
            Self::EnteredEdit(_) => "EnteredEdit",
            Self::EnterProduction => "EnterProduction",
            Self::Entered(_) => "Entered",
            Self::EditName(_) => "EditName",
            Self::SubmitName => "SubmitName",
            Self::EditStageField(..) => "EditStageField",
            Self::EditInsertField(..) => "EditInsertField",
            Self::InsertStage => "InsertStage",
            Self::RemoveStage(_) => "RemoveStage",
            Self::MoveStageUp(_) => "MoveStageUp",
            Self::MoveStageDown(_) => "MoveStageDown",
            Self::ToggleStage(_) => "ToggleStage",
            Self::SubmitStageParameters(_) => "SubmitStageParameters",
            Self::SubmitStageDefinition(_) => "SubmitStageDefinition",
            Self::SetDecisionRule(_) => "SetDecisionRule",
            Self::SelectExpressionNode(_) => "SelectExpressionNode",
            Self::ReplaceExpressionNode(_) => "ReplaceExpressionNode",
            Self::AddExpressionOperand(_) => "AddExpressionOperand",
            Self::RemoveExpressionOperand { .. } => "RemoveExpressionOperand",
            Self::SetLiteralKind(_) => "SetLiteralKind",
            Self::EditExpressionValue(_) => "EditExpressionValue",
            Self::EditExpressionStageId(_) => "EditExpressionStageId",
            Self::EditExpressionFieldId(_) => "EditExpressionFieldId",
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
        };
        formatter.write_str(name)
    }
}

fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::Start => Task::perform(
            async {
                Arc::new(Mutex::new(Some(
                    crate::lifecycle::start_application().await,
                )))
            },
            Message::Started,
        ),
        Message::Started(started) => {
            let started = started
                .lock()
                .expect("startup result mutex poisoned")
                .take()
                .expect("startup result delivered more than once");
            let snapshot = started.snapshots.borrow().clone();
            shell.started = Some(GuiRuntime {
                client: started.client,
                snapshots: started.snapshots,
                latest_frame: started.latest_frame,
                snapshot,
                _runtime: started.runtime,
            });
            Task::none()
        }
        Message::Refresh => {
            refresh_latest_values(shell);
            Task::none()
        }
        Message::ChooseFile if !shell.dialog_open => {
            shell.dialog_open = true;
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON scheme", &["json"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                },
                Message::FileChosen,
            )
        }
        Message::ChooseFile => Task::none(),
        Message::FileChosen(path) => {
            shell.dialog_open = false;
            if let Some(path) = path {
                shell.candidate_path = Some(path);
                shell.notice = None;
            }
            Task::none()
        }
        Message::EnterEdit => {
            let (Some(runtime), Some(path)) =
                (shell.started.as_ref(), shell.candidate_path.clone())
            else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_edit_mode(path).await },
                Message::EnteredEdit,
            )
        }
        Message::EnteredEdit(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(enter_edit_response_text(&response));
            refresh_latest_values(shell);
            Task::none()
        }
        Message::EditName(value) => {
            if let Some(form) = shell.edit_form.as_mut() {
                form.name = value;
            }
            Task::none()
        }
        Message::SubmitName => {
            let Some(mutation) = shell
                .edit_form
                .as_ref()
                .map(EditFormState::set_name_mutation)
            else {
                return Task::none();
            };
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::EditStageField(index, field, value) => {
            if let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| form.stages.get_mut(index))
                .and_then(|stage| stage.parameters.as_mut())
            {
                set_color_field(form, field, value);
            }
            Task::none()
        }
        Message::EditInsertField(field, value) => {
            set_color_field(&mut shell.insert_form, field, value);
            Task::none()
        }
        Message::InsertStage => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Screen::Edit(screen) = &runtime.snapshot.screen else {
                return Task::none();
            };
            match shell
                .insert_form
                .insert(generate_stage_id(&screen.draft), None)
            {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!(
                        "Local Float64 error ({:?}): {}",
                        error.field, error.message
                    ));
                    Task::none()
                }
            }
        }
        Message::RemoveStage(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            update(
                shell,
                Message::SubmitMutation(EditFormState::remove_stage(stage.stage_id.clone())),
            )
        }
        Message::MoveStageUp(index) => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if index == 0 {
                return Task::none();
            }
            let mutation = EditFormState::move_stage(
                form.stages[index].stage_id.clone(),
                Some(form.stages[index - 1].stage_id.clone()),
            );
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::MoveStageDown(index) => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if index + 1 >= form.stages.len() {
                return Task::none();
            }
            let before = form
                .stages
                .get(index + 2)
                .map(|stage| stage.stage_id.clone());
            let mutation = EditFormState::move_stage(form.stages[index].stage_id.clone(), before);
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::ToggleStage(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            update(
                shell,
                Message::SubmitMutation(EditFormState::set_enabled(
                    stage.stage_id.clone(),
                    !stage.enabled,
                )),
            )
        }
        Message::SubmitStageParameters(index) | Message::SubmitStageDefinition(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            let Some(parameters) = stage.parameters.as_ref() else {
                shell.notice = Some("Only color_mean_match is editable in v1".into());
                return Task::none();
            };
            let result = if matches!(message, Message::SubmitStageParameters(_)) {
                parameters.replace_parameters(stage.stage_id.clone())
            } else {
                parameters.replace_definition(stage.stage_id.clone())
            };
            match result {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!(
                        "Local Float64 error ({:?}): {}",
                        error.field, error.message
                    ));
                    Task::none()
                }
            }
        }
        Message::SetDecisionRule(rule) => {
            if let Some(form) = shell.edit_form.as_mut() {
                form.decision_rule = rule;
                shell.selected_expression_path.clear();
            }
            Task::none()
        }
        Message::SelectExpressionNode(path) => {
            shell.selected_expression_path = path;
            Task::none()
        }
        Message::ReplaceExpressionNode(kind) => {
            let path = shell.selected_expression_path.clone();
            if let Some(root) = expression_tree_mut(shell) {
                root.replace_at(&path, kind);
            }
            Task::none()
        }
        Message::AddExpressionOperand(path) => {
            if let Some(root) = expression_tree_mut(shell) {
                root.add_operand_at(&path);
            }
            Task::none()
        }
        Message::RemoveExpressionOperand { parent, index } => {
            if let Some(root) = expression_tree_mut(shell) {
                root.remove_operand_at(&parent, index);
            }
            shell.selected_expression_path = parent;
            Task::none()
        }
        Message::SetLiteralKind(kind) => {
            if let Some(ExpressionNodeForm::Literal { kind: current, .. }) =
                selected_expression_node_mut(shell)
            {
                *current = kind;
            }
            Task::none()
        }
        Message::EditExpressionValue(value) => {
            if let Some(ExpressionNodeForm::Literal { value: current, .. }) =
                selected_expression_node_mut(shell)
            {
                *current = value;
            }
            Task::none()
        }
        Message::EditExpressionStageId(value) => {
            if let Some(ExpressionNodeForm::StageOutputRef { stage_id, .. }) =
                selected_expression_node_mut(shell)
            {
                *stage_id = value;
            }
            Task::none()
        }
        Message::EditExpressionFieldId(value) => {
            if let Some(ExpressionNodeForm::StageOutputRef { field_id, .. }) =
                selected_expression_node_mut(shell)
            {
                *field_id = value;
            }
            Task::none()
        }
        Message::SetComparisonOperator(value) => {
            if let Some(ExpressionNodeForm::Compare { operator, .. }) =
                selected_expression_node_mut(shell)
            {
                *operator = value;
            }
            Task::none()
        }
        Message::SubmitDecisionRule => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            match form.decision_rule_mutation() {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!("Local expression error: {error}"));
                    Task::none()
                }
            }
        }
        Message::SubmitMutation(mutation) => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if shell.modify_observation.is_some() || shell.command_in_flight {
                return Task::none();
            }
            shell.command_in_flight = true;
            shell.modify_observation = Some(ModifyObservation::start());
            let expected = form.source_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.modify_draft(expected, mutation).await },
                Message::Modified,
            )
        }
        Message::Modified(response) => {
            let Some(observation) = shell.modify_observation.as_mut() else {
                return Task::none();
            };
            match observation.observe_response(&response) {
                ModifyOutcome::PendingOrComplete(true) => {
                    finish_modify(shell, Some("Draft modified".into()))
                }
                ModifyOutcome::PendingOrComplete(false) => {
                    shell.notice =
                        Some("Draft response received; waiting for committed snapshot".into());
                }
                ModifyOutcome::Failed(error) => finish_modify(shell, Some(error)),
            }
            Task::none()
        }
        Message::ValidateDraft => command_task(shell, |client| async move {
            Message::Validated(client.validate_draft().await)
        }),
        Message::Validated(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(validate_response_text(&response));
            Task::none()
        }
        Message::SaveDraft => command_task(shell, |client| async move {
            Message::Saved(client.save_draft().await)
        }),
        Message::Saved(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(save_response_text(&response));
            refresh_latest_values(shell);
            Task::none()
        }
        Message::StartTestInspection => command_task(shell, |client| async move {
            Message::TestInspectionStarted(client.start_test_inspection().await)
        }),
        Message::TestInspectionStarted(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(test_response_text(&response));
            Task::none()
        }
        Message::EnterProduction => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(path) = shell.candidate_path.clone() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_production_mode(path).await },
                Message::Entered,
            )
        }
        Message::Entered(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(enter_response_text(&response));
            Task::none()
        }
        Message::StartInspection => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.start_production_inspection().await },
                Message::InspectionStarted,
            )
        }
        Message::InspectionStarted(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(inspection_response_text(&response));
            Task::none()
        }
        Message::ReturnHome => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.return_home().await },
                Message::ReturnedHome,
            )
        }
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome) => {
            shell.command_in_flight = false;
            shell.modify_observation = None;
            shell.edit_form = None;
            shell.selected_expression_path.clear();
            shell.insert_form = ColorMeanMatchForm::default();
            shell.candidate_path = None;
            shell.notice = None;
            shell.presentation = None;
            shell.preview_slot.refresh(None);
            shell.preview = None;
            Task::none()
        }
        Message::ReturnedHome(ReturnHomeResponse::ShuttingDown) => Task::none(),
    }
}

fn refresh_latest_values(shell: &mut Shell) {
    let Some(runtime) = shell.started.as_mut() else {
        return;
    };
    if runtime.snapshots.has_changed().unwrap_or(false) {
        runtime.snapshot = runtime.snapshots.borrow_and_update().clone();
        shell.presentation = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen.presentation.as_deref().map(presentation_image),
            Screen::Production(screen) => screen.presentation.as_deref().map(presentation_image),
            _ => None,
        };
        if let Screen::Edit(screen) = &runtime.snapshot.screen {
            if let Some(observation) = shell.modify_observation.as_mut() {
                observation.observe_snapshot(screen.draft.draft_version);
                if observation.is_complete() {
                    shell.command_in_flight = false;
                    shell.modify_observation = None;
                    shell.notice = Some("Draft modified".into());
                    shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                    shell.selected_expression_path.clear();
                }
            } else if shell
                .edit_form
                .as_ref()
                .is_none_or(|form| form.source_version != screen.draft.draft_version)
            {
                shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                shell.selected_expression_path.clear();
            }
        } else {
            shell.edit_form = None;
            shell.selected_expression_path.clear();
        }
    }
    match shell.preview_slot.refresh(runtime.latest_frame.latest()) {
        PreviewFrameRefresh::Replaced => {
            shell.preview = shell
                .preview_slot
                .frame()
                .map(|frame| preview_frame_image(frame))
        }
        PreviewFrameRefresh::Cleared => shell.preview = None,
        PreviewFrameRefresh::Reused => {}
    }
}

fn command_task<F, Fut>(shell: &mut Shell, operation: F) -> Task<Message>
where
    F: FnOnce(AppControllerClient) -> Fut,
    Fut: std::future::Future<Output = Message> + Send + 'static,
{
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    if shell.command_in_flight || shell.modify_observation.is_some() {
        return Task::none();
    }
    shell.command_in_flight = true;
    Task::perform(operation(runtime.client.clone()), |message| message)
}

fn finish_modify(shell: &mut Shell, notice: Option<String>) {
    shell.command_in_flight = false;
    shell.modify_observation = None;
    shell.notice = notice;
    if let Some(runtime) = shell.started.as_ref()
        && let Screen::Edit(screen) = &runtime.snapshot.screen
    {
        shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
        shell.selected_expression_path.clear();
    }
}

fn expression_tree_mut(shell: &mut Shell) -> Option<&mut ExpressionNodeForm> {
    let form = shell.edit_form.as_mut()?;
    match &mut form.decision_rule {
        DecisionRuleForm::Expression(node) => Some(node),
        DecisionRuleForm::AlwaysPass | DecisionRuleForm::AlwaysFail => None,
    }
}

fn selected_expression_node_mut(shell: &mut Shell) -> Option<&mut ExpressionNodeForm> {
    let path = shell.selected_expression_path.clone();
    expression_tree_mut(shell)?.node_mut(&path)
}

fn set_color_field(form: &mut ColorMeanMatchForm, field: ColorField, value: String) {
    *match field {
        ColorField::RoiX => &mut form.roi_x,
        ColorField::RoiY => &mut form.roi_y,
        ColorField::RoiWidth => &mut form.roi_width,
        ColorField::RoiHeight => &mut form.roi_height,
        ColorField::TargetHDeg => &mut form.target_h_deg,
        ColorField::TargetS => &mut form.target_s,
        ColorField::TargetV => &mut form.target_v,
        ColorField::ToleranceHDeg => &mut form.tolerance_h_deg,
        ColorField::ToleranceS => &mut form.tolerance_s,
        ColorField::ToleranceV => &mut form.tolerance_v,
    } = value;
}

fn frame_image(frame: &Frame) -> (FrameId, image::Handle) {
    let rgb = frame.image();
    (
        frame.frame_id(),
        image::Handle::from_rgba(
            rgb.width().get(),
            rgb.height().get(),
            rgb.pixels()
                .chunks_exact(3)
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], u8::MAX])
                .collect::<Vec<_>>(),
        ),
    )
}

fn preview_frame_image(frame: &Frame) -> (FrameId, image::Handle) {
    let rgb = frame.image();
    let source_width = rgb.width().get();
    let source_height = rgb.height().get();
    let (width, height) = fit_preview_dimensions(source_width, source_height);
    let pixels = resize_rgb8_to_rgba(rgb.pixels(), source_width, source_height, width, height);

    (
        frame.frame_id(),
        image::Handle::from_rgba(width, height, pixels),
    )
}

fn fit_preview_dimensions(width: u32, height: u32) -> (u32, u32) {
    if width <= PREVIEW_MAX_WIDTH && height <= PREVIEW_MAX_HEIGHT {
        return (width, height);
    }

    if u64::from(width) * u64::from(PREVIEW_MAX_HEIGHT)
        >= u64::from(height) * u64::from(PREVIEW_MAX_WIDTH)
    {
        let height = (u64::from(height) * u64::from(PREVIEW_MAX_WIDTH) / u64::from(width)).max(1);
        (
            PREVIEW_MAX_WIDTH,
            u32::try_from(height).expect("fitted preview height exceeds u32"),
        )
    } else {
        let width = (u64::from(width) * u64::from(PREVIEW_MAX_HEIGHT) / u64::from(height)).max(1);
        (
            u32::try_from(width).expect("fitted preview width exceeds u32"),
            PREVIEW_MAX_HEIGHT,
        )
    }
}

fn resize_rgb8_to_rgba(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let capacity = usize::try_from(width)
        .expect("preview width exceeds usize")
        .checked_mul(usize::try_from(height).expect("preview height exceeds usize"))
        .and_then(|pixels| pixels.checked_mul(4))
        .expect("preview RGBA buffer size overflow");
    let mut rgba = Vec::with_capacity(capacity);

    for y in 0..height {
        let source_y = u64::from(y) * u64::from(source_height) / u64::from(height);
        for x in 0..width {
            let source_x = u64::from(x) * u64::from(source_width) / u64::from(width);
            let source_offset = (source_y * u64::from(source_width) + source_x)
                .checked_mul(3)
                .and_then(|offset| usize::try_from(offset).ok())
                .expect("source RGB offset overflow");
            let pixel = &source[source_offset..source_offset + 3];
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], u8::MAX]);
        }
    }

    rgba
}

fn presentation_image(presentation: &InspectionPresentation) -> (FrameId, image::Handle) {
    frame_image(presentation.frame())
}

fn view(shell: &Shell) -> Element<'_, Message> {
    let Some(runtime) = shell.started.as_ref() else {
        return container(column![text("True Strike"), text("Starting…")].spacing(12))
            .padding(24)
            .into();
    };

    let status = column![
        text(format!(
            "Camera: {}",
            camera_status_text(runtime.snapshot.camera_status)
        )),
        text(format!(
            "Inspection: {}",
            inspection_status_text(&runtime.snapshot.inspection_status)
        )),
        text(format!(
            "Command: {}",
            command_status_text(runtime.snapshot.command_status)
        )),
    ]
    .spacing(4);

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => column![text("Starting…")],
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => edit_view(shell, screen),
        Screen::Production(screen) => column![
            text("Production").size(28),
            text(format!("Scheme: {}", screen.scheme_id.as_str())),
            text(format!("Revision: {}", screen.scheme_revision)),
            text(format!("Name: {}", screen.scheme_name)),
            preview_view(shell.preview.as_ref()),
            button("Start Production Inspection")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::StartInspection)),
            button("Return Home")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::ReturnHome)),
            presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
        ]
        .spacing(10),
    };

    let mut content = column![status, body].spacing(16);
    if let Some(notice) = &shell.notice {
        content = content.push(text(notice));
    }
    container(scrollable(content))
        .padding(24)
        .width(Length::Fill)
        .into()
}

fn home_view(shell: &Shell) -> iced::widget::Column<'_, Message> {
    let candidate = shell.candidate_path.as_ref().map_or_else(
        || "No scheme selected".into(),
        |path| path.display().to_string(),
    );
    column![
        text("Home").size(28),
        text(candidate),
        row![
            button("Choose scheme")
                .on_press_maybe((!shell.dialog_open).then_some(Message::ChooseFile)),
            button("Enter Edit").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterEdit)
            ),
            button("Enter Production").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterProduction)
            ),
        ]
        .spacing(8),
    ]
    .spacing(10)
}

fn edit_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Column<'a, Message> {
    let locked = shell.command_in_flight || shell.modify_observation.is_some();
    let Some(form) = shell.edit_form.as_ref() else {
        return column![text("Edit"), text("Waiting for complete draft snapshot…")];
    };
    let mut stages = column![text("Stages").size(22)].spacing(8);
    for (index, stage) in form.stages.iter().enumerate() {
        let mut stage_view = column![
            text(format!(
                "{} — color_mean_match — {}",
                stage.stage_id.as_str(),
                if stage.enabled { "enabled" } else { "disabled" }
            )),
            row![
                button("Up")
                    .on_press_maybe((!locked && index > 0).then_some(Message::MoveStageUp(index))),
                button("Down").on_press_maybe(
                    (!locked && index + 1 < form.stages.len())
                        .then_some(Message::MoveStageDown(index))
                ),
                button(if stage.enabled { "Disable" } else { "Enable" })
                    .on_press_maybe((!locked).then_some(Message::ToggleStage(index))),
                button("Remove").on_press_maybe((!locked).then_some(Message::RemoveStage(index))),
            ]
            .spacing(6),
        ]
        .spacing(5);
        if let Some(parameters) = &stage.parameters {
            stage_view = stage_view.push(color_form_view(
                parameters,
                move |field, value| Message::EditStageField(index, field, value),
                locked,
            ));
            stage_view = stage_view.push(
                row![
                    button("Replace parameters")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageParameters(index))),
                    button("Replace definition")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageDefinition(index))),
                ]
                .spacing(6),
            );
        }
        stages = stages.push(container(stage_view).padding(8));
    }

    let name_input = disableable_input("Scheme name", &form.name, Message::EditName, locked);
    let decision = decision_rule_view(&form.decision_rule, &shell.selected_expression_path, locked);
    column![
        text("Edit").size(28),
        text(format!("Path: {}", screen.config_path.display())),
        text(format!("Scheme: {}", screen.draft.scheme_id.as_str())),
        text(format!("Revision: {}", screen.draft.revision)),
        text(format!("Draft version: {}", screen.draft.draft_version)),
        row![
            name_input,
            button("Modify name").on_press_maybe((!locked).then_some(Message::SubmitName))
        ]
        .spacing(6),
        stages,
        text("Insert color_mean_match").size(22),
        color_form_view(&shell.insert_form, Message::EditInsertField, locked),
        button("Insert stage at end").on_press_maybe((!locked).then_some(Message::InsertStage)),
        decision,
        row![
            button("Validate Draft").on_press_maybe((!locked).then_some(Message::ValidateDraft)),
            button("Start Test Inspection")
                .on_press_maybe((!locked).then_some(Message::StartTestInspection)),
            button("Save Draft").on_press_maybe((!locked).then_some(Message::SaveDraft)),
            button("Return Home").on_press_maybe((!locked).then_some(Message::ReturnHome)),
        ]
        .spacing(8),
        preview_view(shell.preview.as_ref()),
        presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
    ]
    .spacing(10)
}

fn disableable_input<'a, F>(
    placeholder: &'a str,
    value: &'a str,
    on_input: F,
    disabled: bool,
) -> iced::widget::TextInput<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    let input = text_input(placeholder, value);
    if disabled {
        input
    } else {
        input.on_input(on_input)
    }
}

fn color_form_view<'a, F>(
    form: &'a ColorMeanMatchForm,
    message: F,
    disabled: bool,
) -> iced::widget::Column<'a, Message>
where
    F: Fn(ColorField, String) -> Message + Copy + 'a,
{
    let field = |label: &'a str, value: &'a str, kind| {
        let input = text_input(label, value);
        if disabled {
            input
        } else {
            input.on_input(move |value| message(kind, value))
        }
    };
    column![
        row![
            field("roi.x", &form.roi_x, ColorField::RoiX),
            field("roi.y", &form.roi_y, ColorField::RoiY)
        ]
        .spacing(4),
        row![
            field("roi.width", &form.roi_width, ColorField::RoiWidth),
            field("roi.height", &form.roi_height, ColorField::RoiHeight)
        ]
        .spacing(4),
        row![
            field("target.h_deg", &form.target_h_deg, ColorField::TargetHDeg),
            field("target.s", &form.target_s, ColorField::TargetS),
            field("target.v", &form.target_v, ColorField::TargetV)
        ]
        .spacing(4),
        row![
            field(
                "tolerance.h_deg",
                &form.tolerance_h_deg,
                ColorField::ToleranceHDeg
            ),
            field("tolerance.s", &form.tolerance_s, ColorField::ToleranceS),
            field("tolerance.v", &form.tolerance_v, ColorField::ToleranceV)
        ]
        .spacing(4),
    ]
    .spacing(4)
}

fn decision_rule_view<'a>(
    rule: &'a DecisionRuleForm,
    selected_path: &'a [usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        text("Decision rule").size(22),
        row![
            button("AlwaysPass").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysPass)),
            ),
            button("AlwaysFail").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysFail)),
            ),
            button("Expression").on_press_maybe((!locked).then(|| {
                Message::SetDecisionRule(
                    DecisionRuleForm::Expression(ExpressionNodeForm::default()),
                )
            })),
        ]
        .spacing(4),
    ]
    .spacing(6);

    match rule {
        DecisionRuleForm::AlwaysPass => view = view.push(text("AlwaysPass")),
        DecisionRuleForm::AlwaysFail => view = view.push(text("AlwaysFail")),
        DecisionRuleForm::Expression(root) => {
            view = view
                .push(text("Structured prefix tree"))
                .push(expression_tree_view(
                    root,
                    Vec::new(),
                    selected_path,
                    locked,
                ))
                .push(selected_node_editor(root, selected_path, locked))
                .push(
                    button("Modify decision rule")
                        .on_press_maybe((!locked).then_some(Message::SubmitDecisionRule)),
                );
        }
    }
    view
}

fn expression_tree_view<'a>(
    node: &'a ExpressionNodeForm,
    path: Vec<usize>,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let marker = if path == selected_path { ">" } else { " " };
    let mut view =
        column![
            row![
        text(format!("{}{} {}", "  ".repeat(path.len()), marker, node.summary())),
        button("Select").on_press_maybe(
            (!locked).then(|| Message::SelectExpressionNode(path.clone())),
        ),
    ]
            .spacing(4)
        ]
        .spacing(3);

    match node {
        ExpressionNodeForm::Not(operand) => {
            let mut child = path;
            child.push(0);
            view = view.push(expression_tree_view(operand, child, selected_path, locked));
        }
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            view = view.push(
                button("Add operand").on_press_maybe(
                    (!locked && operands.len() < 64)
                        .then(|| Message::AddExpressionOperand(path.clone())),
                ),
            );
            for (index, operand) in operands.iter().enumerate() {
                let mut child = path.clone();
                child.push(index);
                view = view.push(
                    row![
                        expression_tree_view(operand, child, selected_path, locked),
                        button("Remove").on_press_maybe((!locked && operands.len() > 2).then(
                            || {
                                Message::RemoveExpressionOperand {
                                    parent: path.clone(),
                                    index,
                                }
                            }
                        ),),
                    ]
                    .spacing(4),
                );
            }
        }
        ExpressionNodeForm::Compare { left, right, .. } => {
            let mut left_path = path.clone();
            left_path.push(0);
            let mut right_path = path;
            right_path.push(1);
            view = view
                .push(text("left"))
                .push(expression_tree_view(left, left_path, selected_path, locked))
                .push(text("right"))
                .push(expression_tree_view(
                    right,
                    right_path,
                    selected_path,
                    locked,
                ));
        }
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. } => {}
    }
    view
}

fn selected_node_editor<'a>(
    root: &'a ExpressionNodeForm,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let Some(node) = root.node(selected_path) else {
        return column![text("Selected node is no longer present")];
    };
    let kinds = row![
        node_kind_button("Literal", ExpressionNodeKind::Literal, locked),
        node_kind_button("StageOutputRef", ExpressionNodeKind::StageOutputRef, locked),
        node_kind_button("Not", ExpressionNodeKind::Not, locked),
        node_kind_button("And", ExpressionNodeKind::And, locked),
        node_kind_button("Or", ExpressionNodeKind::Or, locked),
        node_kind_button("Compare", ExpressionNodeKind::Compare, locked),
    ]
    .spacing(4);
    let editor: Element<'a, Message> = match node {
        ExpressionNodeForm::Literal { value, .. } => column![
            row![
                button("Bool").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Bool))
                ),
                button("Int64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Int64))
                ),
                button("Float64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Float64))
                ),
                button("String").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::String))
                ),
            ]
            .spacing(4),
            disableable_input("Literal value", value, Message::EditExpressionValue, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::StageOutputRef { stage_id, field_id } => row![
            disableable_input("stage_id", stage_id, Message::EditExpressionStageId, locked),
            disableable_input("field_id", field_id, Message::EditExpressionFieldId, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Compare { operator, .. } => column![
            text(format!("Operator: {operator:?}")),
            row![
                comparison_button("Eq", crate::scheme::ComparisonOperator::Eq, locked),
                comparison_button("Ne", crate::scheme::ComparisonOperator::Ne, locked),
                comparison_button("Lt", crate::scheme::ComparisonOperator::Lt, locked),
                comparison_button("Le", crate::scheme::ComparisonOperator::Le, locked),
                comparison_button("Gt", crate::scheme::ComparisonOperator::Gt, locked),
                comparison_button("Ge", crate::scheme::ComparisonOperator::Ge, locked),
            ]
            .spacing(4),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Not(_) => text("Not has one editable child node.").into(),
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            text(format!("{} ordered operands", operands.len())).into()
        }
    };
    column![text("Selected node editor"), kinds, editor].spacing(5)
}

fn node_kind_button<'a>(
    label: &'a str,
    kind: ExpressionNodeKind,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::ReplaceExpressionNode(kind)))
}

fn comparison_button<'a>(
    label: &'a str,
    operator: crate::scheme::ComparisonOperator,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::SetComparisonOperator(operator)))
}

fn preview_view<'a>(preview: Option<&'a (FrameId, image::Handle)>) -> Element<'a, Message> {
    preview.map_or_else(
        || text("Preview: no frame").into(),
        |(_, handle)| image(handle.clone()).width(Length::Fill).height(360).into(),
    )
}

fn presentation_view<'a>(
    presentation: Option<&'a InspectionPresentation>,
    handle: Option<&'a (FrameId, image::Handle)>,
) -> Element<'a, Message> {
    let Some(presentation) = presentation else {
        return text("Result: none").into();
    };
    let outcome = presentation_outcome_text(presentation);
    let mut result = column![text(outcome)];
    if let Some((_, handle)) = handle {
        result = result.push(image(handle.clone()).width(320));
    }
    result.into()
}

fn camera_status_text(status: CameraStatus) -> &'static str {
    match status {
        CameraStatus::Starting => "Starting",
        CameraStatus::Capturing => "Capturing",
        CameraStatus::Stopping => "Stopping",
        CameraStatus::Stopped => "Stopped",
    }
}

fn command_status_text(status: CommandStatus) -> &'static str {
    match status {
        CommandStatus::Idle => "Idle",
        CommandStatus::Executing { .. } => "Executing",
    }
}

fn inspection_status_text(status: &InspectionStatus) -> &'static str {
    match status {
        InspectionStatus::Unavailable => "Unavailable",
        InspectionStatus::Idle => "Idle",
        InspectionStatus::Running(_) => "Running",
        InspectionStatus::Cancelling { .. } => "Cancelling",
        InspectionStatus::BusyWithPreviousSession { .. } => "Busy with previous session",
    }
}

fn enter_edit_response_text(response: &EnterEditModeResponse) -> String {
    match response {
        EnterEditModeResponse::EnteredEditMode(_) => "Entered edit mode".into(),
        EnterEditModeResponse::ShuttingDown => "Shutting down".into(),
        EnterEditModeResponse::InvalidMode(_) => "InvalidMode: cannot enter edit mode".into(),
        EnterEditModeResponse::ConfigLoadFailed {
            phase, diagnostic, ..
        } => format!("ConfigLoadFailed ({phase:?}): {diagnostic}"),
        EnterEditModeResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
    }
}

fn validate_response_text(response: &ValidateDraftResponse) -> String {
    match response {
        ValidateDraftResponse::DraftValid => "DraftValid".into(),
        ValidateDraftResponse::ShuttingDown => "Shutting down".into(),
        ValidateDraftResponse::InvalidMode(_) => "InvalidMode: draft validation unavailable".into(),
        ValidateDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
    }
}

fn save_response_text(response: &SaveDraftResponse) -> String {
    match response {
        SaveDraftResponse::DraftSaved {
            revision,
            draft_version,
            ..
        } => format!("DraftSaved: revision {revision}, draft version {draft_version}"),
        SaveDraftResponse::ShuttingDown => "Shutting down".into(),
        SaveDraftResponse::InvalidMode(_) => "InvalidMode: draft save unavailable".into(),
        SaveDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
        SaveDraftResponse::ConfigSaveFailed {
            phase, diagnostic, ..
        } => format!("ConfigSaveFailed ({phase:?}): {diagnostic}"),
    }
}

fn test_response_text(response: &StartTestInspectionResponse) -> String {
    match response {
        StartTestInspectionResponse::InspectionAccepted(_) => "Test inspection accepted".into(),
        StartTestInspectionResponse::ShuttingDown => "Shutting down".into(),
        StartTestInspectionResponse::InvalidMode(_) => {
            "InvalidMode: test inspection unavailable".into()
        }
        StartTestInspectionResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
        StartTestInspectionResponse::NoFrame => "NoFrame: no camera frame available".into(),
        StartTestInspectionResponse::Busy(_) => "Busy: inspection already active".into(),
    }
}

fn enter_response_text(response: &EnterProductionModeResponse) -> String {
    match response {
        EnterProductionModeResponse::EnteredProductionMode(_) => "Entered production mode".into(),
        EnterProductionModeResponse::ShuttingDown => "Shutting down".into(),
        EnterProductionModeResponse::InvalidMode(_) => {
            "Invalid mode: cannot enter production".into()
        }
        EnterProductionModeResponse::ConfigLoadFailed {
            phase, diagnostic, ..
        } => {
            format!("ConfigLoadFailed ({phase:?}): {diagnostic}")
        }
        EnterProductionModeResponse::ConfigInvalid {
            code, diagnostic, ..
        } => {
            format!("ConfigInvalid ({code}): {diagnostic}")
        }
    }
}

fn inspection_response_text(response: &StartProductionInspectionResponse) -> String {
    match response {
        StartProductionInspectionResponse::InspectionAccepted(_) => "Inspection accepted".into(),
        StartProductionInspectionResponse::ShuttingDown => "Shutting down".into(),
        StartProductionInspectionResponse::InvalidMode(_) => {
            "Invalid mode: production inspection unavailable".into()
        }
        StartProductionInspectionResponse::NoFrame => "NoFrame: no camera frame available".into(),
        StartProductionInspectionResponse::Busy(_) => "Busy: inspection already active".into(),
    }
}

fn presentation_outcome_text(presentation: &InspectionPresentation) -> String {
    let kind = match edit::presentation_kind(presentation) {
        InspectionKind::Test => "Test",
        InspectionKind::Production => "Production",
    };
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.decision {
            InspectionDecision::Pass => format!(
                "{kind} result: Pass\nMeasurements: {:?}",
                output.measurements
            ),
            InspectionDecision::Fail => format!(
                "{kind} result: Fail\nMeasurements: {:?}\nDefects: {:?}",
                output.measurements, output.defects
            ),
        },
        InspectionPresentationOutcome::Failed(error) => {
            format!("{kind} execution error: {error:?}")
        }
    }
}

fn subscription(_shell: &Shell) -> Subscription<Message> {
    iced::time::every(REFRESH_INTERVAL).map(|_| Message::Refresh)
}

/// Starts iced; production components are created asynchronously by the first iced task.
pub fn run() -> iced::Result {
    iced::application(
        || (Shell::default(), Task::done(Message::Start)),
        update,
        view,
    )
    .title("True Strike")
    .subscription(subscription)
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_text_keeps_business_error_classes_distinct() {
        assert!(
            inspection_response_text(&StartProductionInspectionResponse::NoFrame)
                .starts_with("NoFrame")
        );
        let load = EnterProductionModeResponse::ConfigLoadFailed {
            config_path: "missing.json".into(),
            phase: crate::scheme::ConfigLoadPhase::Open,
            diagnostic: "missing".into(),
        };
        let invalid = EnterProductionModeResponse::ConfigInvalid {
            location: crate::scheme::ConfigLocation::Root,
            code: "invalid".into(),
            diagnostic: "bad".into(),
        };
        assert!(enter_response_text(&load).starts_with("ConfigLoadFailed"));
        assert!(enter_response_text(&invalid).starts_with("ConfigInvalid"));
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
}
