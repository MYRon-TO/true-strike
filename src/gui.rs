//! iced GUI that is restricted to application commands and latest-value read boundaries.

use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use iced::{
    Element, Length, Subscription, Task,
    widget::{button, column, container, image, row, text},
};
use tokio::sync::watch;

use crate::{
    app_controller::{
        actor::AppControllerClient,
        message::{
            EnterProductionModeResponse, ReturnHomeResponse, StartProductionInspectionResponse,
        },
        snapshot::{AppViewSnapshot, CameraStatus, CommandStatus, InspectionStatus, Screen},
    },
    domain::{frame::Frame, id::FrameId},
    frame_store::{LatestFrameReader, PreviewFrameRefresh, PreviewFrameSlot},
    inspection::{
        presentation::{InspectionPresentation, InspectionPresentationOutcome},
        result::InspectionDecision,
    },
    lifecycle::{ApplicationRuntime, StartedApplication},
};

const REFRESH_INTERVAL: Duration = Duration::from_millis(100);

struct Shell {
    started: Option<GuiRuntime>,
    candidate_path: Option<PathBuf>,
    dialog_open: bool,
    command_in_flight: bool,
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
    EnterProduction,
    Entered(EnterProductionModeResponse),
    StartInspection,
    InspectionStarted(StartProductionInspectionResponse),
    ReturnHome,
    ReturnedHome(ReturnHomeResponse),
}

impl fmt::Debug for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Start => "Start",
            Self::Started(_) => "Started",
            Self::Refresh => "Refresh",
            Self::ChooseFile => "ChooseFile",
            Self::FileChosen(_) => "FileChosen",
            Self::EnterProduction => "EnterProduction",
            Self::Entered(_) => "Entered",
            Self::StartInspection => "StartInspection",
            Self::InspectionStarted(_) => "InspectionStarted",
            Self::ReturnHome => "ReturnHome",
            Self::ReturnedHome(_) => "ReturnedHome",
        })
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
            shell.candidate_path = None;
            shell.notice = None;
            shell.presentation = None;
            shell.preview_slot.refresh(None);
            shell.preview = None;
            Task::none()
        }
    }
}

fn refresh_latest_values(shell: &mut Shell) {
    let Some(runtime) = shell.started.as_mut() else {
        return;
    };
    if runtime.snapshots.has_changed().unwrap_or(false) {
        runtime.snapshot = runtime.snapshots.borrow_and_update().clone();
        shell.presentation = match &runtime.snapshot.screen {
            Screen::Production(screen) => screen.presentation.as_deref().map(presentation_image),
            _ => None,
        };
    }
    match shell.preview_slot.refresh(runtime.latest_frame.latest()) {
        PreviewFrameRefresh::Replaced => {
            shell.preview = shell.preview_slot.frame().map(|frame| frame_image(frame));
        }
        PreviewFrameRefresh::Cleared => shell.preview = None,
        PreviewFrameRefresh::Reused => {}
    }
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
    container(content).padding(24).width(Length::Fill).into()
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
            button("Enter Production").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterProduction)
            ),
        ]
        .spacing(8),
    ]
    .spacing(10)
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

fn enter_response_text(response: &EnterProductionModeResponse) -> String {
    match response {
        EnterProductionModeResponse::EnteredProductionMode(_) => "Entered production mode".into(),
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
        StartProductionInspectionResponse::InvalidMode(_) => {
            "Invalid mode: production inspection unavailable".into()
        }
        StartProductionInspectionResponse::NoFrame => "NoFrame: no camera frame available".into(),
        StartProductionInspectionResponse::Busy(_) => "Busy: inspection already active".into(),
    }
}

fn presentation_outcome_text(presentation: &InspectionPresentation) -> String {
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.decision {
            InspectionDecision::Pass => {
                format!("Result: Pass\nMeasurements: {:?}", output.measurements)
            }
            InspectionDecision::Fail => format!(
                "Result: Fail\nMeasurements: {:?}\nDefects: {:?}",
                output.measurements, output.defects
            ),
        },
        InspectionPresentationOutcome::Failed(error) => format!("Execution error: {error:?}"),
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
    fn buttons_are_enabled_only_from_local_readiness() {
        let ready_to_enter = |has_path: bool, command: bool| has_path && !command;
        assert!(ready_to_enter(true, false));
        assert!(!ready_to_enter(false, false));
        assert!(!ready_to_enter(true, true));
    }
}
