//! Serialized application lifecycle owner and reliable foreground-command boundary.

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

#[cfg(test)]
use super::message::ShapePreprocessing;
use crate::application::authoring::{AuthoringContext, AuthoringService};
#[cfg(test)]
#[allow(unused_imports)]
use crate::application::authoring::{PreparedColorAuthoring, PreparedShapeAuthoring};
use crate::application::presentation::OperatorPresentationRegistry;
#[cfg(test)]
use crate::scheme::operators::color_measurement::ColorMeasurementOutcome;

use crate::{
    camera::{adapter::CameraDeviceFactory, message::CameraActorProjection},
    domain::{
        id::{ChannelId, CommandSeq, FrameIdGenerator, ModeSessionIdGenerator},
        time::UtcClock,
    },
    frame_store::{ChannelFrameStore, LatestFrameReader},
    inspection::{
        actor::InspectionActorClient,
        message::{
            CancelInspectionForSession, InspectionActorProjection, InspectionEvent, InspectionKind,
            InspectionScope, SubmitInspection, SubmitInspectionResponse,
        },
        worker::InspectionWorker,
    },
    inspection_plan::InspectionTaskPlan,
    scheme::{
        AppCommandError, DraftMutation, InspectionSchemeConfig, LoadedEditScheme,
        LoadedProductionScheme, SchemeManager,
    },
};

use super::{
    binding::{BindingInvalid, BindingScope, CameraBinding, validate_bindings},
    message::{
        BeginPairingResponse, CameraUnavailable, CameraUnavailableReason, CancelPairingResponse,
        CaptureId, ChannelSummary, ColorExtractionSource, EnterEditModeResponse,
        EnterProductionModeResponse, EnumerateCameraDevicesResponse, ExtractColorTargetResponse,
        ExtractShapeTemplateResponse, InvalidMode, ListSchemeChannelsResponse, ModifyDraftResponse,
        OpenEditChannelsResponse, PairingId, PairingInvalid, PairingSource, ReturnHomeResponse,
        SaveDraftResponse, ShapeExtractionSource, ShutdownCompleted, StartDevicePreviewResponse,
        StartProductionInspectionResponse, StartTestInspectionResponse, StopDevicePreviewResponse,
        ValidateDraftResponse,
    },
    snapshot::{
        AppViewSnapshot, CameraSessionStatus, CameraStatus, CommandStatus, ForegroundOperation,
        PairingStatus, PreviewStatus, compose_snapshot,
    },
    state::{AppMode, AppState, ApplicationLifecycle},
};

const COMMAND_MAILBOX_CAPACITY: usize = 16;

#[derive(Clone, Default)]
struct CameraProjection {
    channels: CameraStatus,
    pairing: Option<PairingStatus>,
}

type SubmitFuture<'a> = Pin<Box<dyn Future<Output = SubmitInspectionResponse> + Send + 'a>>;

trait InspectionCommands: Send + Sync {
    fn submit(&self, request: SubmitInspection) -> SubmitFuture<'_>;
    fn cancel_for_session(&self, request: CancelInspectionForSession);
}

mod client;
mod driver;
mod editing;
mod sessions;
mod shutdown;
mod timing;
use sessions::{ModePreparationError, OpenBatch, Sessions};
use timing::{RequestTimer, Timings};

pub use client::AppControllerClient;
use client::{Command, InternalMessage, PendingCommand};

use driver::run_driver;

impl InspectionCommands for InspectionActorClient {
    fn submit(&self, request: SubmitInspection) -> SubmitFuture<'_> {
        Box::pin(InspectionActorClient::submit(self, request))
    }

    fn cancel_for_session(&self, request: CancelInspectionForSession) {
        InspectionActorClient::cancel_for_session(self, request);
    }
}

#[cfg(test)]
#[allow(dead_code)]
trait ColorExtraction: Send + Sync {
    fn measure(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
    ) -> ColorMeasurementOutcome;
}

#[cfg(test)]
#[allow(dead_code)]
struct SharedColorExtraction;

#[cfg(test)]
impl ColorExtraction for SharedColorExtraction {
    fn measure(
        &self,
        _frame: &crate::domain::frame::Frame,
        _roi: crate::scheme::NormalizedRoi,
    ) -> ColorMeasurementOutcome {
        ColorMeasurementOutcome::Completed(
            crate::scheme::operators::color_measurement::RoiColorMeasurement {
                mean_r: 0.25,
                mean_g: 0.5,
                mean_b: 0.75,
                mean_h_deg: 210.0,
                mean_s: 2.0 / 3.0,
                mean_v: 0.75,
                pixel_count: 1,
            },
        )
    }
}

#[cfg(test)]
#[allow(dead_code)]
trait ShapeExtraction: Send + Sync {
    fn extract(
        &self,
        frame: &crate::domain::frame::Frame,
        roi: crate::scheme::NormalizedRoi,
        thresholds: crate::shape::preprocess::EdgeThresholds,
    ) -> crate::shape::preprocess::ExtractionOutcome;
}

#[cfg(test)]
#[allow(dead_code)]
struct SharedShapeExtraction;

#[cfg(test)]
impl ShapeExtraction for SharedShapeExtraction {
    fn extract(
        &self,
        _frame: &crate::domain::frame::Frame,
        _roi: crate::scheme::NormalizedRoi,
        _thresholds: crate::shape::preprocess::EdgeThresholds,
    ) -> crate::shape::preprocess::ExtractionOutcome {
        panic!("unexpected use of the no-op shape authoring script")
    }
}

/// Core shutdown ownership transferred into the unique lifecycle coordinator.
#[doc(hidden)]
pub struct AppControllerShutdownDependencies {
    inspection_client: InspectionActorClient,
    inspection_driver: JoinHandle<()>,
    inspection_worker: InspectionWorker,
    camera_stop_deadline: std::time::Duration,
    worker_close_deadline: std::time::Duration,
    actor_close_deadline: std::time::Duration,
    #[cfg(any(test, feature = "test-support"))]
    stage_receipts: Option<mpsc::UnboundedSender<ShutdownStage>>,
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[doc(hidden)]
pub enum ShutdownStage {
    CameraStopped,
    InspectionIdle,
    WorkerClosed,
    ActorClosed,
    StoreCleared,
}

impl AppControllerShutdownDependencies {
    #[doc(hidden)]
    pub fn new(
        inspection_client: InspectionActorClient,
        inspection_driver: JoinHandle<()>,
        inspection_worker: InspectionWorker,
        config: crate::config::AppConfig,
    ) -> Self {
        Self {
            inspection_client,
            inspection_driver,
            inspection_worker,
            camera_stop_deadline: config.camera_stop_deadline,
            worker_close_deadline: config.inspection_worker_shutdown_deadline,
            actor_close_deadline: config.inspection_actor_shutdown_deadline,
            #[cfg(any(test, feature = "test-support"))]
            stage_receipts: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_stage_receipts(mut self, receipts: mpsc::UnboundedSender<ShutdownStage>) -> Self {
        self.stage_receipts = Some(receipts);
        self
    }
}

#[derive(Clone)]
#[doc(hidden)]
pub struct CameraSessionDependencies {
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: Arc<FrameIdGenerator>,
}

impl CameraSessionDependencies {
    #[doc(hidden)]
    pub fn new(
        factory: Arc<dyn CameraDeviceFactory>,
        clock: Arc<dyn UtcClock>,
        frame_ids: Arc<FrameIdGenerator>,
    ) -> Self {
        Self {
            factory,
            clock,
            frame_ids,
        }
    }
}

pub struct AppController {
    pub client: AppControllerClient,
    pub snapshots: watch::Receiver<AppViewSnapshot>,
    startup: oneshot::Receiver<()>,
    pub completion: JoinHandle<()>,
}

impl AppController {
    /// Waits for the non-device core `Running + Home` startup boundary.
    pub async fn wait_until_running(&mut self) {
        (&mut self.startup)
            .await
            .expect("app controller dropped startup confirmation");
    }
}

/// Spawns the unique application lifecycle and mode-state owner.
#[must_use]
#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn spawn_app_controller(
    camera: CameraSessionDependencies,
    scheme_manager: SchemeManager,
    store: ChannelFrameStore,
    inspection: InspectionActorClient,
    authoring: Arc<dyn AuthoringService>,
    presentation_registry: Arc<OperatorPresentationRegistry>,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    shutdown: AppControllerShutdownDependencies,
) -> AppController {
    spawn_app_controller_with_commands(
        camera,
        scheme_manager,
        store,
        Arc::new(inspection),
        authoring,
        presentation_registry,
        inspection_projection,
        inspection_events,
        Some(shutdown),
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_app_controller_with_commands(
    camera: CameraSessionDependencies,
    scheme_manager: SchemeManager,
    store: ChannelFrameStore,
    inspection: Arc<dyn InspectionCommands>,
    authoring: Arc<dyn AuthoringService>,
    presentation_registry: Arc<OperatorPresentationRegistry>,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    shutdown: Option<AppControllerShutdownDependencies>,
) -> AppController {
    let (mailbox, commands) = mpsc::channel(COMMAND_MAILBOX_CAPACITY);
    let initial = compose_snapshot(
        ApplicationLifecycle::Starting,
        None,
        CameraStatus::new(),
        &inspection_projection.borrow(),
        CommandStatus::Idle,
        &presentation_registry,
    );
    let (snapshots, snapshot_receiver) = watch::channel(initial);
    let (startup, startup_receiver) = oneshot::channel();
    let completion = tokio::spawn(run_driver(
        camera,
        scheme_manager,
        store,
        inspection,
        authoring,
        presentation_registry,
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

const fn operation(command: &Command) -> ForegroundOperation {
    match command {
        Command::BeginPairing { .. } => ForegroundOperation::BeginningPairing,
        Command::StartDevicePreview { .. } => ForegroundOperation::StartingDevicePreview,
        Command::StopDevicePreview { .. } => ForegroundOperation::StoppingDevicePreview,
        Command::CancelPairing { .. } => ForegroundOperation::CancellingPairing,
        Command::ListSchemeChannels { .. } => ForegroundOperation::ListingSchemeChannels,
        Command::OpenEditChannels { .. } => ForegroundOperation::OpeningCamera,
        Command::EnumerateCameraDevices(_) => ForegroundOperation::EnumeratingCameraDevices,
        Command::EnterEditMode { .. } => ForegroundOperation::EnteringEditMode,
        Command::EnterProductionMode { .. } => ForegroundOperation::EnteringProductionMode,
        Command::ModifyDraft { .. } | Command::CancelAuthoring { .. } => {
            ForegroundOperation::ModifyingDraft
        }
        Command::ExtractColorTarget { .. } | Command::ConfirmColorForInsert { .. } => {
            ForegroundOperation::ExtractingColorTarget
        }
        Command::ExtractShapeTemplate { .. } => ForegroundOperation::ExtractingShapeTemplate,
        Command::ValidateDraft(_) => ForegroundOperation::ValidatingDraft,
        Command::SaveDraft(_) => ForegroundOperation::SavingDraft,
        Command::StartTestInspection(..) => ForegroundOperation::StartingTestInspection,
        Command::StartProductionInspection(_) => ForegroundOperation::StartingProductionInspection,
        Command::ReturnHome(_) => ForegroundOperation::ReturningHome,
        Command::Shutdown(_) => panic!("Shutdown has no foreground operation"),
    }
}

const fn internal_command_seq(message: &InternalMessage) -> CommandSeq {
    match message {
        InternalMessage::ChannelsListed { command_seq, .. }
        | InternalMessage::PreviewOpened { command_seq, .. }
        | InternalMessage::PreviewsStopped { command_seq }
        | InternalMessage::EditOpened { command_seq, .. }
        | InternalMessage::CameraDevicesEnumerated { command_seq, .. }
        | InternalMessage::EditPrepared { command_seq, .. }
        | InternalMessage::ProductionPrepared { command_seq, .. }
        | InternalMessage::DraftValidated { command_seq, .. }
        | InternalMessage::DraftSaved { command_seq, .. }
        | InternalMessage::TestPlanBuilt { command_seq, .. }
        | InternalMessage::ColorTargetExtracted { command_seq, .. }
        | InternalMessage::ShapeTemplateExtracted { command_seq, .. }
        | InternalMessage::CameraSessionStopped { command_seq } => *command_seq,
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
        expected: match expected {
            AppMode::Home => &[AppMode::Home],
            AppMode::EditMode => &[AppMode::EditMode],
            AppMode::ProductionMode => &[AppMode::ProductionMode],
        },
    }
}

fn finish(
    snapshots: &watch::Sender<AppViewSnapshot>,
    presentation_registry: &OperatorPresentationRegistry,
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    camera_projection: &watch::Receiver<CameraProjection>,
    inspection_projection: &watch::Receiver<InspectionActorProjection>,
    command_status: &mut CommandStatus,
) {
    *command_status = CommandStatus::Idle;
    publish(
        snapshots,
        presentation_registry,
        lifecycle,
        app_state,
        camera_projection.borrow().clone(),
        &inspection_projection.borrow(),
        *command_status,
    );
}

fn publish(
    snapshots: &watch::Sender<AppViewSnapshot>,
    presentation_registry: &OperatorPresentationRegistry,
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    camera_projection: CameraProjection,
    inspection_projection: &InspectionActorProjection,
    command_status: CommandStatus,
) {
    let mut snapshot = compose_snapshot(
        lifecycle,
        Some(app_state),
        camera_projection.channels,
        inspection_projection,
        command_status,
        presentation_registry,
    );
    snapshot.pairing_status = camera_projection.pairing;
    snapshots.send_replace(snapshot);
}

#[cfg(test)]
#[path = "actor_tests/mod.rs"]
mod tests;
