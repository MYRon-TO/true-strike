//! Serialized application lifecycle owner and reliable foreground-command boundary.

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::scheme::operators::color_measurement::ColorMeasurementOutcome;

use crate::{
    camera::{
        actor::{CameraActorClient, CameraActorShutdown},
        message::CameraActorProjection,
    },
    domain::id::{CommandSeq, ModeSessionIdGenerator},
    frame_store::{LatestFrameReader, LatestFrameShutdown},
    inspection::{
        actor::InspectionActorClient,
        message::{
            CancelInspectionForSession, InspectionActorProjection, InspectionEvent, InspectionKind,
            SubmitInspection, SubmitInspectionResponse,
        },
        worker::InspectionWorker,
    },
    scheme::{
        AppCommandError, DraftMutation, InspectionSchemeConfig, LoadedEditScheme,
        LoadedProductionScheme, SchemeManager,
    },
};

use super::{
    message::{
        EnterEditModeResponse, EnterProductionModeResponse, ExtractColorTargetResponse,
        ExtractShapeTemplateResponse, InvalidMode, ModifyDraftResponse, ReturnHomeResponse,
        SaveDraftResponse, ShapeExtractionSource, ShapePreprocessing, ShutdownCompleted,
        StartProductionInspectionResponse, StartTestInspectionResponse, ValidateDraftResponse,
    },
    snapshot::{AppViewSnapshot, CommandStatus, ForegroundOperation, compose_snapshot},
    state::{AppMode, AppState, ApplicationLifecycle},
};

const COMMAND_MAILBOX_CAPACITY: usize = 16;

type SubmitFuture<'a> = Pin<Box<dyn Future<Output = SubmitInspectionResponse> + Send + 'a>>;

trait InspectionCommands: Send + Sync {
    fn submit(&self, request: SubmitInspection) -> SubmitFuture<'_>;
    fn cancel_for_session(&self, request: CancelInspectionForSession);
}

impl InspectionCommands for InspectionActorClient {
    fn submit(&self, request: SubmitInspection) -> SubmitFuture<'_> {
        Box::pin(InspectionActorClient::submit(self, request))
    }

    fn cancel_for_session(&self, request: CancelInspectionForSession) {
        InspectionActorClient::cancel_for_session(self, request);
    }
}

trait ColorExtraction: Send + Sync {
    fn measure(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
    ) -> ColorMeasurementOutcome;
}

struct SharedColorExtraction;

impl ColorExtraction for SharedColorExtraction {
    fn measure(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
    ) -> ColorMeasurementOutcome {
        crate::scheme::operators::color_measurement::measure_roi_color(frame, roi, None)
    }
}

trait ShapeExtraction: Send + Sync {
    fn extract(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
        thresholds: crate::shape::preprocess::EdgeThresholds,
    ) -> crate::shape::preprocess::ExtractionOutcome;
}

struct SharedShapeExtraction;

impl ShapeExtraction for SharedShapeExtraction {
    fn extract(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
        thresholds: crate::shape::preprocess::EdgeThresholds,
    ) -> crate::shape::preprocess::ExtractionOutcome {
        crate::shape::preprocess::extract_shape_template(frame, roi, thresholds, None)
    }
}

/// Core shutdown ownership transferred into the unique lifecycle coordinator.
///
/// Step 4 only establishes ownership. The ordered protocol consumes these capabilities in step 5.
#[allow(
    dead_code,
    reason = "step 4 transfers these capabilities before step 5 implements their ordered consumption"
)]
pub(crate) struct AppControllerShutdownDependencies {
    camera_shutdown: CameraActorShutdown,
    camera_driver: JoinHandle<()>,
    inspection_client: InspectionActorClient,
    inspection_driver: JoinHandle<()>,
    inspection_worker: InspectionWorker,
    store_shutdown: LatestFrameShutdown,
    camera_stop_deadline: std::time::Duration,
    worker_close_deadline: std::time::Duration,
    actor_close_deadline: std::time::Duration,
}

impl AppControllerShutdownDependencies {
    pub(crate) fn new(
        camera_shutdown: CameraActorShutdown,
        camera_driver: JoinHandle<()>,
        inspection_client: InspectionActorClient,
        inspection_driver: JoinHandle<()>,
        inspection_worker: InspectionWorker,
        store_shutdown: LatestFrameShutdown,
        config: crate::config::AppConfig,
    ) -> Self {
        Self {
            camera_shutdown,
            camera_driver,
            inspection_client,
            inspection_driver,
            inspection_worker,
            store_shutdown,
            camera_stop_deadline: config.camera_stop_deadline,
            worker_close_deadline: config.inspection_worker_shutdown_deadline,
            actor_close_deadline: config.inspection_actor_shutdown_deadline,
        }
    }
}

enum Command {
    EnterEditMode(PathBuf, oneshot::Sender<EnterEditModeResponse>),
    EnterProductionMode(PathBuf, oneshot::Sender<EnterProductionModeResponse>),
    ModifyDraft {
        expected_draft_version: u64,
        mutation: DraftMutation,
        respond: oneshot::Sender<ModifyDraftResponse>,
    },
    ExtractColorTarget {
        expected_draft_version: u64,
        stage_id: crate::domain::id::StageId,
        respond: oneshot::Sender<ExtractColorTargetResponse>,
    },
    ExtractShapeTemplate {
        expected_draft_version: u64,
        source: ShapeExtractionSource,
        respond: oneshot::Sender<ExtractShapeTemplateResponse>,
    },
    ValidateDraft(oneshot::Sender<ValidateDraftResponse>),
    SaveDraft(oneshot::Sender<SaveDraftResponse>),
    StartTestInspection(oneshot::Sender<StartTestInspectionResponse>),
    StartProductionInspection(oneshot::Sender<StartProductionInspectionResponse>),
    ReturnHome(oneshot::Sender<ReturnHomeResponse>),
    Shutdown(oneshot::Sender<ShutdownCompleted>),
}

#[derive(Debug)]
enum InternalMessage {
    EditLoaded {
        command_seq: CommandSeq,
        result: Result<LoadedEditScheme, AppCommandError>,
    },
    SchemeLoaded {
        command_seq: CommandSeq,
        result: Result<LoadedProductionScheme, AppCommandError>,
    },
    DraftValidated {
        command_seq: CommandSeq,
        result: Result<(), AppCommandError>,
    },
    DraftSaved {
        command_seq: CommandSeq,
        result: Result<(), AppCommandError>,
    },
    TestPlanBuilt {
        command_seq: CommandSeq,
        result: Result<Arc<crate::scheme::InspectionPlan>, AppCommandError>,
    },
    ColorTargetExtracted {
        command_seq: CommandSeq,
        result: ColorMeasurementOutcome,
    },
    ShapeTemplateExtracted {
        command_seq: CommandSeq,
        result: crate::shape::preprocess::ExtractionOutcome,
    },
}

enum PendingCommand {
    EnterEdit {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnterEditModeResponse>,
    },
    EnterProduction {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnterProductionModeResponse>,
    },
    Validate {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ValidateDraftResponse>,
    },
    Save {
        command_seq: CommandSeq,
        respond: oneshot::Sender<SaveDraftResponse>,
        saved_config: InspectionSchemeConfig,
        draft_version: u64,
    },
    Test {
        command_seq: CommandSeq,
        respond: oneshot::Sender<StartTestInspectionResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
    },
    ExtractColor {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ExtractColorTargetResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
        draft_version: u64,
        stage_id: crate::domain::id::StageId,
        roi: crate::scheme::NormalizedRoi,
        frame: Arc<crate::domain::frame::Frame>,
    },
    ExtractShape {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ExtractShapeTemplateResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
        draft_version: u64,
        source_stage_id: Option<crate::domain::id::StageId>,
        roi: crate::scheme::NormalizedRoi,
        preprocessing: ShapePreprocessing,
        frame: Arc<crate::domain::frame::Frame>,
    },
}

impl PendingCommand {
    const fn command_seq(&self) -> CommandSeq {
        match self {
            Self::EnterEdit { command_seq, .. }
            | Self::EnterProduction { command_seq, .. }
            | Self::Validate { command_seq, .. }
            | Self::Save { command_seq, .. }
            | Self::Test { command_seq, .. }
            | Self::ExtractColor { command_seq, .. }
            | Self::ExtractShape { command_seq, .. } => *command_seq,
        }
    }
}

/// Cloneable reliable command boundary for the application controller.
#[derive(Clone)]
pub struct AppControllerClient {
    mailbox: mpsc::Sender<Command>,
}

impl AppControllerClient {
    pub async fn enter_edit_mode(&self, path: PathBuf) -> EnterEditModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterEditMode(path, respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EnterEditMode response")
    }

    pub async fn modify_draft(
        &self,
        expected_draft_version: u64,
        mutation: DraftMutation,
    ) -> ModifyDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ModifyDraft {
                expected_draft_version,
                mutation,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ModifyDraft response")
    }

    pub async fn extract_color_target(
        &self,
        expected_draft_version: u64,
        stage_id: crate::domain::id::StageId,
    ) -> ExtractColorTargetResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ExtractColorTarget {
                expected_draft_version,
                stage_id,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ExtractColorTarget response")
    }

    pub async fn extract_shape_template(
        &self,
        expected_draft_version: u64,
        source: ShapeExtractionSource,
    ) -> ExtractShapeTemplateResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ExtractShapeTemplate {
                expected_draft_version,
                source,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ExtractShapeTemplate response")
    }

    pub async fn validate_draft(&self) -> ValidateDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ValidateDraft(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ValidateDraft response")
    }

    pub async fn save_draft(&self) -> SaveDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::SaveDraft(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped SaveDraft response")
    }

    pub async fn start_test_inspection(&self) -> StartTestInspectionResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::StartTestInspection(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped StartTestInspection response")
    }
    pub async fn enter_production_mode(&self, path: PathBuf) -> EnterProductionModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterProductionMode(path, respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EnterProductionMode response")
    }

    pub async fn start_production_inspection(&self) -> StartProductionInspectionResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::StartProductionInspection(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped StartProductionInspection response")
    }

    pub async fn return_home(&self) -> ReturnHomeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ReturnHome(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ReturnHome response")
    }

    /// Requests the unique graceful shutdown flow and waits for its reliable completion.
    pub async fn shutdown(&self) -> ShutdownCompleted {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::Shutdown(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped Shutdown response")
    }
}

/// Supervised application-controller driver and its external boundaries.
pub struct AppController {
    pub client: AppControllerClient,
    pub snapshots: watch::Receiver<AppViewSnapshot>,
    startup: oneshot::Receiver<()>,
    pub completion: JoinHandle<()>,
}

impl AppController {
    /// Waits for the reliable `CameraCapturing` startup boundary.
    pub async fn wait_until_running(&mut self) {
        (&mut self.startup)
            .await
            .expect("app controller dropped startup confirmation");
    }
}

/// Spawns the unique application lifecycle and mode-state owner.
#[must_use]
pub(crate) fn spawn_app_controller(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: InspectionActorClient,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    shutdown: AppControllerShutdownDependencies,
) -> AppController {
    spawn_app_controller_with_commands(
        camera,
        scheme_manager,
        latest_frame,
        Arc::new(inspection),
        Arc::new(SharedColorExtraction),
        Arc::new(SharedShapeExtraction),
        inspection_projection,
        inspection_events,
        Some(shutdown),
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_app_controller_with_commands(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: Arc<dyn InspectionCommands>,
    extraction: Arc<dyn ColorExtraction>,
    shape_extraction: Arc<dyn ShapeExtraction>,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    shutdown: Option<AppControllerShutdownDependencies>,
) -> AppController {
    let (mailbox, commands) = mpsc::channel(COMMAND_MAILBOX_CAPACITY);
    let initial = compose_snapshot(
        ApplicationLifecycle::Starting,
        None,
        *camera.projection().borrow(),
        &inspection_projection.borrow(),
        CommandStatus::Idle,
    );
    let (snapshots, snapshot_receiver) = watch::channel(initial);
    let (startup, startup_receiver) = oneshot::channel();
    let completion = tokio::spawn(run_driver(
        camera,
        scheme_manager,
        latest_frame,
        inspection,
        extraction,
        shape_extraction,
        commands,
        inspection_projection,
        inspection_events,
        snapshots,
        startup,
        shutdown,
    ));
    AppController {
        client: AppControllerClient { mailbox },
        snapshots: snapshot_receiver,
        startup: startup_receiver,
        completion,
    }
}

mod driver;
mod shutdown;

use driver::run_driver;

const fn operation(command: &Command) -> ForegroundOperation {
    match command {
        Command::EnterEditMode(_, _) => ForegroundOperation::EnteringEditMode,
        Command::EnterProductionMode(_, _) => ForegroundOperation::EnteringProductionMode,
        Command::ModifyDraft { .. } => ForegroundOperation::ModifyingDraft,
        Command::ExtractColorTarget { .. } => ForegroundOperation::ExtractingColorTarget,
        Command::ExtractShapeTemplate { .. } => ForegroundOperation::ExtractingShapeTemplate,
        Command::ValidateDraft(_) => ForegroundOperation::ValidatingDraft,
        Command::SaveDraft(_) => ForegroundOperation::SavingDraft,
        Command::StartTestInspection(_) => ForegroundOperation::StartingTestInspection,
        Command::StartProductionInspection(_) => ForegroundOperation::StartingProductionInspection,
        Command::ReturnHome(_) => ForegroundOperation::ReturningHome,
        Command::Shutdown(_) => panic!("Shutdown has no foreground operation"),
    }
}

const fn internal_command_seq(message: &InternalMessage) -> CommandSeq {
    match message {
        InternalMessage::EditLoaded { command_seq, .. }
        | InternalMessage::SchemeLoaded { command_seq, .. }
        | InternalMessage::DraftValidated { command_seq, .. }
        | InternalMessage::DraftSaved { command_seq, .. }
        | InternalMessage::TestPlanBuilt { command_seq, .. }
        | InternalMessage::ColorTargetExtracted { command_seq, .. }
        | InternalMessage::ShapeTemplateExtracted { command_seq, .. } => *command_seq,
    }
}

const fn invalid_mode(
    command: super::message::AppCommandKind,
    actual: AppMode,
    expected: AppMode,
) -> InvalidMode {
    InvalidMode {
        command,
        actual,
        expected,
    }
}

fn finish(
    snapshots: &watch::Sender<AppViewSnapshot>,
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    camera_projection: &watch::Receiver<CameraActorProjection>,
    inspection_projection: &watch::Receiver<InspectionActorProjection>,
    command_status: &mut CommandStatus,
) {
    *command_status = CommandStatus::Idle;
    publish(
        snapshots,
        lifecycle,
        app_state,
        *camera_projection.borrow(),
        &inspection_projection.borrow(),
        *command_status,
    );
}

fn publish(
    snapshots: &watch::Sender<AppViewSnapshot>,
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    camera_projection: CameraActorProjection,
    inspection_projection: &InspectionActorProjection,
    command_status: CommandStatus,
) {
    snapshots.send_replace(compose_snapshot(
        lifecycle,
        Some(app_state),
        camera_projection,
        inspection_projection,
        command_status,
    ));
}

#[cfg(test)]
#[path = "actor_tests/mod.rs"]
mod tests;
