//! Serialized application lifecycle owner and reliable foreground-command boundary.

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        actor::{CameraActorClient, CameraActorShutdown},
        message::{CameraActorProjection, StartCameraResponse, StopCameraResponse},
    },
    domain::id::{CommandSeq, CommandSeqGenerator, ModeSessionIdGenerator},
    frame_store::{LatestFrameReader, LatestFrameShutdown},
    inspection::{
        actor::InspectionActorClient,
        message::{
            CancelCurrentForShutdown, CancelCurrentForShutdownResponse, CancelInspectionForSession,
            InspectionActorProjection, InspectionEvent, InspectionKind, SubmitInspection,
            SubmitInspectionResponse,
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
        EnterEditModeResponse, EnterProductionModeResponse, InvalidMode, ModifyDraftResponse,
        ReturnHomeResponse, SaveDraftResponse, ShutdownCompleted,
        StartProductionInspectionResponse, StartTestInspectionResponse, ValidateDraftResponse,
    },
    snapshot::{AppViewSnapshot, CommandStatus, ForegroundOperation, compose_snapshot},
    state::{AppMode, AppState, ApplicationLifecycle, EditMode, Home, ProductionMode},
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
}

impl PendingCommand {
    const fn command_seq(&self) -> CommandSeq {
        match self {
            Self::EnterEdit { command_seq, .. }
            | Self::EnterProduction { command_seq, .. }
            | Self::Validate { command_seq, .. }
            | Self::Save { command_seq, .. }
            | Self::Test { command_seq, .. } => *command_seq,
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
        inspection_projection,
        inspection_events,
        Some(shutdown),
    )
}

fn spawn_app_controller_with_commands(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: Arc<dyn InspectionCommands>,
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

#[allow(clippy::too_many_arguments)]
async fn run_driver(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: Arc<dyn InspectionCommands>,
    mut commands: mpsc::Receiver<Command>,
    mut inspection_projection: watch::Receiver<InspectionActorProjection>,
    mut inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    snapshots: watch::Sender<AppViewSnapshot>,
    startup: oneshot::Sender<()>,
    shutdown: Option<AppControllerShutdownDependencies>,
) {
    let mut shutdown = shutdown;
    assert_eq!(
        camera.start().await,
        StartCameraResponse::CameraCapturing,
        "camera rejected initial application startup"
    );

    // Home and Running become valid together; no AppState exists before this boundary.
    let lifecycle = ApplicationLifecycle::Running;
    let mut app_state = AppState::Home(Home);
    let mut camera_projection = camera.projection();
    let mut command_status = CommandStatus::Idle;
    publish(
        &snapshots,
        lifecycle,
        &app_state,
        *camera_projection.borrow_and_update(),
        &inspection_projection.borrow_and_update(),
        command_status,
    );
    startup
        .send(())
        .expect("application startup requester dropped confirmation");

    let command_sequences = CommandSeqGenerator::new();
    let mode_sessions = ModeSessionIdGenerator::new();
    let mut pending_command: Option<PendingCommand> = None;
    let mut scheme_task: Option<JoinHandle<InternalMessage>> = None;
    loop {
        tokio::select! {
            command = commands.recv(), if pending_command.is_none() => {
                let command = command.expect("app controller command mailbox closed unexpectedly");
                if let Command::Shutdown(respond) = command {
                    let dependencies = shutdown.take().expect("app controller has no formal shutdown ownership");
                    run_shutdown(
                        camera,
                        commands,
                        camera_projection,
                        inspection_projection,
                        inspection_events,
                        snapshots,
                        app_state,
                        dependencies,
                        respond,
                    ).await;
                    return;
                }
                let (operation, command_seq) = (operation(&command), command_sequences.next());
                command_status = CommandStatus::Executing { command_seq, operation };
                publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                tokio::task::yield_now().await;
                match command {
                    Command::EnterEditMode(path, respond) => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterEditModeResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::EnterEditMode, app_state.mode(), AppMode::Home))).expect("EnterEditMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterEdit { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::EditLoaded { command_seq, result: manager.load_for_edit(path).await }
                            }));
                        }
                    }
                    Command::EnterProductionMode(path, respond) => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterProductionModeResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::EnterProductionMode, app_state.mode(), AppMode::Home))).expect("EnterProductionMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterProduction { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::SchemeLoaded { command_seq, result: manager.load_for_production(path).await }
                            }));
                        }
                    }
                    Command::ModifyDraft { expected_draft_version, mutation, respond } => {
                        let response = if let AppState::EditMode(edit) = &mut app_state {
                            if expected_draft_version != edit.draft_version {
                                ModifyDraftResponse::DraftVersionConflict { expected: expected_draft_version, actual: edit.draft_version }
                            } else {
                                match scheme_manager.apply_mutation(&edit.draft_config, mutation) {
                                    Ok(candidate) => {
                                        let version = edit.draft_version.checked_add(1).expect("draft_version exhausted");
                                        edit.draft_config = candidate;
                                        edit.draft_version = version;
                                        ModifyDraftResponse::DraftModified(version)
                                    }
                                    Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ModifyDraftResponse::ConfigInvalid { location, code, diagnostic },
                                    Err(error) => panic!("mutation returned unrelated error: {error:?}"),
                                }
                            }
                        } else {
                            ModifyDraftResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::ModifyDraft, app_state.mode(), AppMode::EditMode))
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ModifyDraft requester dropped response");
                    }
                    Command::ValidateDraft(respond) => {
                        if let AppState::EditMode(edit) = &app_state {
                            pending_command = Some(PendingCommand::Validate { command_seq, respond });
                            let manager = scheme_manager.clone();
                            let config = edit.draft_config.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::DraftValidated { command_seq, result: manager.validate_draft(config).await }
                            }));
                        } else {
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(ValidateDraftResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::ValidateDraft, app_state.mode(), AppMode::EditMode))).expect("ValidateDraft requester dropped response");
                        }
                    }
                    Command::SaveDraft(respond) => {
                        if let AppState::EditMode(edit) = &app_state {
                            let revision = edit.draft_config.revision.checked_add(1).expect("scheme revision exhausted");
                            let draft_version = edit.draft_version.checked_add(1).expect("draft_version exhausted");
                            let mut saved_config = edit.draft_config.clone();
                            saved_config.revision = revision;
                            let path = edit.config_path.clone();
                            pending_command = Some(PendingCommand::Save { command_seq, respond, saved_config: saved_config.clone(), draft_version });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::DraftSaved { command_seq, result: manager.save_draft(path, saved_config).await }
                            }));
                        } else {
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(SaveDraftResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::SaveDraft, app_state.mode(), AppMode::EditMode))).expect("SaveDraft requester dropped response");
                        }
                    }
                    Command::StartTestInspection(respond) => {
                        if let AppState::EditMode(edit) = &app_state {
                            let mode_session_id = edit.mode_session_id;
                            let config = edit.draft_config.clone();
                            pending_command = Some(PendingCommand::Test { command_seq, respond, mode_session_id });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::TestPlanBuilt { command_seq, result: manager.build_test_plan(config).await }
                            }));
                        } else {
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(StartTestInspectionResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::StartTestInspection, app_state.mode(), AppMode::EditMode))).expect("StartTestInspection requester dropped response");
                        }
                    }
                    Command::StartProductionInspection(respond) => {
                        let result = if let AppState::ProductionMode(production) = &app_state {
                            let mode_session_id = production.mode_session_id;
                            let plan = Arc::clone(&production.production_plan);
                            if let Some(frame) = latest_frame.latest() {
                                match inspection.submit(SubmitInspection { mode_session_id, inspection_kind: InspectionKind::Production, frame, plan }).await {
                                    SubmitInspectionResponse::Accepted(metadata) => StartProductionInspectionResponse::InspectionAccepted(metadata),
                                    SubmitInspectionResponse::Busy(metadata) => StartProductionInspectionResponse::Busy(metadata),
                                }
                            } else { StartProductionInspectionResponse::NoFrame }
                        } else {
                            StartProductionInspectionResponse::InvalidMode(invalid_mode(super::message::AppCommandKind::StartProductionInspection, app_state.mode(), AppMode::ProductionMode))
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(result).expect("StartProductionInspection requester dropped response");
                    }
                    Command::ReturnHome(respond) => {
                        let closed_session = app_state.mode_session_id();
                        if let Some(mode_session_id) = closed_session {
                            app_state = AppState::Home(Home);
                            publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                            inspection.cancel_for_session(CancelInspectionForSession { mode_session_id });
                        }
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                    }
                    Command::Shutdown(_) => unreachable!("Shutdown is handled before foreground sequencing"),
                }
            }
            completion = async { scheme_task.as_mut().expect("guarded Scheme Manager task missing").await }, if scheme_task.is_some() => {
                let message = completion.unwrap_or_else(|error| panic!("Scheme Manager waiting task failed: {error}"));
                scheme_task.take();
                let pending = pending_command.take().expect("Scheme Manager completion without current command");
                assert_eq!(pending.command_seq(), internal_command_seq(&message), "Scheme Manager completion generation mismatch");
                match (pending, message) {
                    (PendingCommand::EnterEdit { respond, .. }, InternalMessage::EditLoaded { result, .. }) => {
                        let response = match result {
                            Ok(loaded) => { let id = mode_sessions.next(); app_state = AppState::EditMode(EditMode { mode_session_id: id, config_path: loaded.config_path, draft_config: loaded.config, draft_version: 0, presentation: None }); EnterEditModeResponse::EnteredEditMode(id) }
                            Err(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic }) => EnterEditModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => EnterEditModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("edit load returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterEditMode requester dropped response");
                    }
                    (PendingCommand::EnterProduction { respond, .. }, InternalMessage::SchemeLoaded { result, .. }) => {
                        let response = match result {
                            Ok(loaded) => { let id = mode_sessions.next(); app_state = AppState::ProductionMode(ProductionMode { mode_session_id: id, config_path: loaded.config_path, loaded_config: loaded.config, production_plan: loaded.plan, presentation: None }); EnterProductionModeResponse::EnteredProductionMode(id) }
                            Err(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic }) => EnterProductionModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => EnterProductionModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("production load returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterProductionMode requester dropped response");
                    }
                    (PendingCommand::Validate { respond, .. }, InternalMessage::DraftValidated { result, .. }) => {
                        let response = match result { Ok(()) => ValidateDraftResponse::DraftValid, Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ValidateDraftResponse::ConfigInvalid { location, code, diagnostic }, Err(error) => panic!("validation returned unrelated error: {error:?}") };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ValidateDraft requester dropped response");
                    }
                    (PendingCommand::Save { respond, saved_config, draft_version, .. }, InternalMessage::DraftSaved { result, .. }) => {
                        let response = match result {
                            Ok(()) => { let AppState::EditMode(edit) = &mut app_state else { panic!("save completion outside EditMode") }; edit.draft_config = saved_config; edit.draft_version = draft_version; SaveDraftResponse::DraftSaved { scheme_id: edit.draft_config.scheme_id.clone(), revision: edit.draft_config.revision, draft_version } }
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => SaveDraftResponse::ConfigInvalid { location, code, diagnostic },
                            Err(AppCommandError::ConfigSaveFailed { config_path, phase, diagnostic }) => SaveDraftResponse::ConfigSaveFailed { config_path, phase, diagnostic },
                            Err(error) => panic!("save returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("SaveDraft requester dropped response");
                    }
                    (PendingCommand::Test { respond, mode_session_id, .. }, InternalMessage::TestPlanBuilt { result, .. }) => {
                        let response = match result {
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => StartTestInspectionResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("test plan returned unrelated error: {error:?}"),
                            Ok(plan) => if let Some(frame) = latest_frame.latest() { match inspection.submit(SubmitInspection { mode_session_id, inspection_kind: InspectionKind::Test, frame, plan }).await { SubmitInspectionResponse::Accepted(metadata) => StartTestInspectionResponse::InspectionAccepted(metadata), SubmitInspectionResponse::Busy(metadata) => StartTestInspectionResponse::Busy(metadata) } } else { StartTestInspectionResponse::NoFrame },
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("StartTestInspection requester dropped response");
                    }
                    _ => panic!("Scheme Manager completion type mismatch"),
                }
            }
            changed = camera_projection.changed() => {
                changed.expect("camera projection sender closed unexpectedly");
                publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow_and_update(), &inspection_projection.borrow(), command_status);
            }
            changed = inspection_projection.changed() => {
                changed.expect("inspection projection sender closed unexpectedly");
                publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow_and_update(), command_status);
            }
            event = inspection_events.recv() => {
                let event = event.expect("inspection event channel closed unexpectedly");
                let presentation = match event {
                    InspectionEvent::InspectionCompleted { presentation }
                    | InspectionEvent::InspectionFailed { presentation } => Some(presentation),
                    InspectionEvent::InspectionTimedOut { .. } => None,
                };
                if lifecycle == ApplicationLifecycle::Running && let Some(presentation) = presentation {
                    let session = presentation.metadata().mode_session_id();
                    let slot = match &mut app_state {
                        AppState::EditMode(edit) if edit.mode_session_id == session => Some(&mut edit.presentation),
                        AppState::ProductionMode(production) if production.mode_session_id == session => Some(&mut production.presentation),
                        _ => None,
                    };
                    if let Some(slot) = slot {
                        *slot = Some(Arc::new(presentation));
                        publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_shutdown(
    camera: CameraActorClient,
    mut commands: mpsc::Receiver<Command>,
    mut camera_projection: watch::Receiver<CameraActorProjection>,
    mut inspection_projection: watch::Receiver<InspectionActorProjection>,
    mut inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    snapshots: watch::Sender<AppViewSnapshot>,
    app_state: AppState,
    shutdown: AppControllerShutdownDependencies,
    first_waiter: oneshot::Sender<ShutdownCompleted>,
) {
    snapshots.send_replace(compose_snapshot(
        ApplicationLifecycle::ShuttingDown,
        None,
        *camera_projection.borrow(),
        &inspection_projection.borrow(),
        CommandStatus::Idle,
    ));
    let mut waiters = vec![first_waiter];

    let stop = camera.stop();
    tokio::pin!(stop);
    let stop_response = wait_with_deadline(
        &mut stop,
        shutdown.camera_stop_deadline,
        "camera stop",
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &mut waiters,
        false,
    )
    .await;
    assert_eq!(
        stop_response,
        StopCameraResponse::CameraStopped,
        "Running application camera was not started during shutdown"
    );

    let inspection_for_cancel = shutdown.inspection_client.clone();
    let cancel = inspection_for_cancel.cancel_current_for_shutdown(CancelCurrentForShutdown);
    tokio::pin!(cancel);
    let cancel_response = wait_without_deadline(
        &mut cancel,
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &mut waiters,
        false,
    )
    .await;
    assert!(matches!(
        cancel_response,
        CancelCurrentForShutdownResponse::InspectionBecameIdle(_)
    ));

    let worker_close = shutdown.inspection_worker.close();
    tokio::pin!(worker_close);
    wait_with_deadline(
        &mut worker_close,
        shutdown.worker_close_deadline,
        "inspection worker close",
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &mut waiters,
        false,
    )
    .await
    .unwrap_or_else(|error| panic!("inspection worker close failed: {error}"));

    let inspection_for_close = shutdown.inspection_client.clone();
    let actor_close = inspection_for_close.close();
    tokio::pin!(actor_close);
    wait_with_deadline(
        &mut actor_close,
        shutdown.actor_close_deadline,
        "inspection actor close",
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &mut waiters,
        true,
    )
    .await;
    shutdown
        .inspection_driver
        .await
        .expect("inspection actor driver panicked or was cancelled");

    drop(app_state);
    shutdown.store_shutdown.clear();
    drop(shutdown.inspection_client);
    // Releasing the stopped camera communication boundary is a reliable completion fact while
    // the controller continues servicing the shutdown mailbox.
    let camera_finish = shutdown.camera_shutdown.finish(shutdown.camera_driver);
    tokio::pin!(camera_finish);
    wait_without_deadline(
        &mut camera_finish,
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &mut waiters,
        true,
    )
    .await;
    drop(inspection_projection);
    drop(inspection_events);

    snapshots.send_replace(compose_snapshot(
        ApplicationLifecycle::Terminated,
        None,
        CameraActorProjection::Stopped,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
    ));
    for waiter in waiters {
        waiter
            .send(ShutdownCompleted)
            .unwrap_or_else(|_| panic!("Shutdown requester dropped response"));
    }
}

#[allow(clippy::too_many_arguments)]
async fn wait_with_deadline<T>(
    future: &mut (impl Future<Output = T> + Unpin),
    deadline: std::time::Duration,
    stage: &'static str,
    commands: &mut mpsc::Receiver<Command>,
    events: &mut mpsc::UnboundedReceiver<InspectionEvent>,
    camera_projection: &mut watch::Receiver<CameraActorProjection>,
    inspection_projection: &mut watch::Receiver<InspectionActorProjection>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
    allow_inspection_close: bool,
) -> T {
    let elapsed = tokio::time::sleep(deadline);
    tokio::pin!(elapsed);
    loop {
        tokio::select! {
            biased;
            result = &mut *future => return result,
            () = &mut elapsed => panic!("{stage} deadline elapsed before reliable confirmation"),
            command = commands.recv() => reject_during_shutdown(command, waiters),
            event = events.recv() => if event.is_none() && !allow_inspection_close { panic!("inspection event channel closed before actor close") },
            changed = camera_projection.changed() => changed.expect("camera projection closed before camera shutdown release"),
            changed = inspection_projection.changed() => if changed.is_err() && !allow_inspection_close { panic!("inspection projection closed before actor close") },
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn wait_without_deadline<T>(
    future: &mut (impl Future<Output = T> + Unpin),
    commands: &mut mpsc::Receiver<Command>,
    events: &mut mpsc::UnboundedReceiver<InspectionEvent>,
    camera_projection: &mut watch::Receiver<CameraActorProjection>,
    inspection_projection: &mut watch::Receiver<InspectionActorProjection>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
    allow_channel_close: bool,
) -> T {
    loop {
        tokio::select! {
            result = &mut *future => return result,
            command = commands.recv() => reject_during_shutdown(command, waiters),
            event = events.recv() => if event.is_none() && !allow_channel_close { panic!("inspection event channel closed before actor close") },
            changed = camera_projection.changed() => if changed.is_err() && !allow_channel_close { panic!("camera projection closed before shutdown release") },
            changed = inspection_projection.changed() => if changed.is_err() && !allow_channel_close { panic!("inspection projection closed before actor close") },
        }
    }
}

fn reject_during_shutdown(
    command: Option<Command>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
) {
    let command = command.expect("app controller command mailbox closed during shutdown");
    match command {
        Command::Shutdown(respond) => waiters.push(respond),
        Command::EnterEditMode(_, respond) => respond
            .send(EnterEditModeResponse::ShuttingDown)
            .expect("EnterEditMode requester dropped response"),
        Command::EnterProductionMode(_, respond) => respond
            .send(EnterProductionModeResponse::ShuttingDown)
            .expect("EnterProductionMode requester dropped response"),
        Command::ModifyDraft { respond, .. } => respond
            .send(ModifyDraftResponse::ShuttingDown)
            .expect("ModifyDraft requester dropped response"),
        Command::ValidateDraft(respond) => respond
            .send(ValidateDraftResponse::ShuttingDown)
            .expect("ValidateDraft requester dropped response"),
        Command::SaveDraft(respond) => respond
            .send(SaveDraftResponse::ShuttingDown)
            .expect("SaveDraft requester dropped response"),
        Command::StartTestInspection(respond) => respond
            .send(StartTestInspectionResponse::ShuttingDown)
            .expect("StartTestInspection requester dropped response"),
        Command::StartProductionInspection(respond) => respond
            .send(StartProductionInspectionResponse::ShuttingDown)
            .expect("StartProductionInspection requester dropped response"),
        Command::ReturnHome(respond) => respond
            .send(ReturnHomeResponse::ShuttingDown)
            .expect("ReturnHome requester dropped response"),
    }
}

const fn operation(command: &Command) -> ForegroundOperation {
    match command {
        Command::EnterEditMode(_, _) => ForegroundOperation::EnteringEditMode,
        Command::EnterProductionMode(_, _) => ForegroundOperation::EnteringProductionMode,
        Command::ModifyDraft { .. } => ForegroundOperation::ModifyingDraft,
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
        | InternalMessage::TestPlanBuilt { command_seq, .. } => *command_seq,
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
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    use super::*;

    struct TestInspection;

    impl InspectionCommands for TestInspection {
        fn submit(&self, _request: SubmitInspection) -> SubmitFuture<'_> {
            Box::pin(async { panic!("unexpected inspection submission") })
        }

        fn cancel_for_session(&self, _request: CancelInspectionForSession) {}
    }

    #[derive(Default)]
    struct RecordingInspection {
        responses: Mutex<VecDeque<SubmitInspectionResponse>>,
        requests: Mutex<Vec<SubmitInspection>>,
        cancellations: Mutex<Vec<ModeSessionId>>,
        cancel_probe: Mutex<Option<Box<dyn Fn() + Send>>>,
    }

    impl RecordingInspection {
        fn respond_with(&self, response: SubmitInspectionResponse) {
            self.responses.lock().unwrap().push_back(response);
        }
    }

    impl InspectionCommands for RecordingInspection {
        fn submit(&self, request: SubmitInspection) -> SubmitFuture<'_> {
            self.requests.lock().unwrap().push(request);
            let response = self.responses.lock().unwrap().pop_front().unwrap();
            Box::pin(async move { response })
        }

        fn cancel_for_session(&self, request: CancelInspectionForSession) {
            if let Some(probe) = self.cancel_probe.lock().unwrap().as_ref() {
                probe();
            }
            self.cancellations
                .lock()
                .unwrap()
                .push(request.mode_session_id);
        }
    }
    use crate::{
        camera::{
            actor::spawn_camera_actor,
            fake::{
                FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakePixelFormat, FakeSourceImage,
            },
        },
        domain::{
            frame::{Frame, Rgb8Image},
            id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionId, SchemeId},
            time::{SystemUtcClock, UtcTimestamp},
        },
        frame_store::{LatestFrameWriter, latest_frame_store},
        inspection::{
            presentation::{InspectionPresentation, InspectionPresentationOutcome},
            result::{
                DecisionRuleKind, InspectionCoreOutput, InspectionDecision, InspectionError,
                Visualization,
            },
        },
        scheme::OperatorRegistry,
    };

    const VALID_EMPTY: &[u8] = br#"{
        "format_version": 1,
        "scheme_id": "empty_production",
        "revision": 1,
        "name": "Empty production",
        "stages": [],
        "decision_rule": {"kind": "always_pass"}
    }"#;

    fn controller() -> (
        AppController,
        crate::camera::actor::CameraActor,
        FakeBarrier,
        watch::Sender<InspectionActorProjection>,
        mpsc::UnboundedSender<InspectionEvent>,
    ) {
        controller_with_manager(SchemeManager::new(Arc::new(OperatorRegistry::formal())))
    }

    fn controller_with_manager(
        scheme_manager: SchemeManager,
    ) -> (
        AppController,
        crate::camera::actor::CameraActor,
        FakeBarrier,
        watch::Sender<InspectionActorProjection>,
        mpsc::UnboundedSender<InspectionEvent>,
    ) {
        let barrier = FakeBarrier::new();
        let (factory, _) =
            FakeCameraFactory::scripted([FakeCaptureStep::Block(barrier.clone())], false);
        let (writer, reader) = latest_frame_store();
        let camera = spawn_camera_actor(
            writer,
            Arc::new(factory),
            Arc::new(SystemUtcClock),
            FrameIdGenerator::new(),
        );
        let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let controller = spawn_app_controller_with_commands(
            camera.client.clone(),
            scheme_manager,
            reader,
            Arc::new(TestInspection),
            projection_rx,
            events_rx,
            None,
        );
        (controller, camera, barrier, projection_tx, events_tx)
    }

    fn recording_controller() -> (
        AppController,
        crate::camera::actor::CameraActor,
        FakeBarrier,
        LatestFrameWriter,
        Arc<RecordingInspection>,
        watch::Sender<InspectionActorProjection>,
        mpsc::UnboundedSender<InspectionEvent>,
    ) {
        let barrier = FakeBarrier::new();
        let (factory, _) =
            FakeCameraFactory::scripted([FakeCaptureStep::Block(barrier.clone())], false);
        let (writer, reader) = latest_frame_store();
        let camera = spawn_camera_actor(
            writer,
            Arc::new(factory),
            Arc::new(SystemUtcClock),
            FrameIdGenerator::new(),
        );
        let (store_writer, store_reader) = latest_frame_store();
        let inspection = Arc::new(RecordingInspection::default());
        let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let controller = spawn_app_controller_with_commands(
            camera.client.clone(),
            SchemeManager::new(Arc::new(OperatorRegistry::formal())),
            store_reader,
            inspection.clone(),
            projection_rx,
            events_rx,
            None,
        );
        drop(reader);
        (
            controller,
            camera,
            barrier,
            store_writer,
            inspection,
            projection_tx,
            events_tx,
        )
    }

    fn frame(pixel: u8) -> Arc<Frame> {
        Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(i64::from(pixel), 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![pixel; 3]).unwrap(),
        ))
    }

    fn metadata(
        session: ModeSessionId,
        frame: &Frame,
    ) -> crate::inspection::message::InspectionMetadata {
        crate::inspection::message::InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            session,
            InspectionKind::Production,
            frame.frame_id(),
            SchemeId::new("empty_production").unwrap(),
            1,
            UtcTimestamp::new(2, 0).unwrap(),
        )
    }

    fn completed(
        metadata: crate::inspection::message::InspectionMetadata,
        frame: Arc<Frame>,
    ) -> InspectionPresentation {
        InspectionPresentation::new(
            metadata,
            frame,
            InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Pass,
                measurements: vec![],
                defects: vec![],
                visualization: Visualization::None,
            }),
        )
    }

    fn failed(
        metadata: crate::inspection::message::InspectionMetadata,
        frame: Arc<Frame>,
    ) -> InspectionPresentation {
        InspectionPresentation::new(
            metadata,
            frame,
            InspectionPresentationOutcome::Failed(InspectionError::DecisionEvaluationFailed {
                decision_rule_kind: DecisionRuleKind::AlwaysPass,
                code: "failed".into(),
                diagnostic: "failed".into(),
            }),
        )
    }

    mod startup {
        use super::*;
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn starting_then_running_home_without_waiting_for_a_frame() {
            let (mut app, camera, barrier, _projection, _events) = controller();
            assert_eq!(
                app.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Starting
            );
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Unavailable
            ));
            app.wait_until_running().await;
            assert_eq!(
                app.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Running
            );
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod shutdown {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_is_unique_rejects_commands_and_terminates_after_components_close() {
            let barrier = FakeBarrier::new();
            let (factory, _) = FakeCameraFactory::scripted(
                [
                    FakeCaptureStep::Block(barrier.clone()),
                    FakeCaptureStep::Image(FakeSourceImage {
                        width: 1,
                        height: 1,
                        stride: 3,
                        format: FakePixelFormat::Rgb8,
                        bytes: vec![0, 0, 0],
                    }),
                ],
                false,
            );
            let mut application =
                crate::lifecycle::start_application_with_camera_factory(Arc::new(factory)).await;
            let first_client = application.client.clone();
            let second_client = application.client.clone();
            let first = tokio::spawn(async move { first_client.shutdown().await });

            application
                .snapshots
                .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::ShuttingDown)
                .await
                .expect("shutdown snapshot sender closed");

            assert_eq!(
                application
                    .client
                    .enter_edit_mode(PathBuf::from("ignored"))
                    .await,
                EnterEditModeResponse::ShuttingDown
            );
            assert_eq!(
                application
                    .client
                    .enter_production_mode(PathBuf::from("ignored"))
                    .await,
                EnterProductionModeResponse::ShuttingDown
            );
            assert_eq!(
                application
                    .client
                    .modify_draft(0, DraftMutation::SetName("ignored".into()))
                    .await,
                ModifyDraftResponse::ShuttingDown
            );
            assert_eq!(
                application.client.validate_draft().await,
                ValidateDraftResponse::ShuttingDown
            );
            assert_eq!(
                application.client.save_draft().await,
                SaveDraftResponse::ShuttingDown
            );
            assert_eq!(
                application.client.start_test_inspection().await,
                StartTestInspectionResponse::ShuttingDown
            );
            assert_eq!(
                application.client.start_production_inspection().await,
                StartProductionInspectionResponse::ShuttingDown
            );
            assert_eq!(
                application.client.return_home().await,
                ReturnHomeResponse::ShuttingDown
            );
            assert_eq!(
                application.snapshots.borrow().lifecycle,
                ApplicationLifecycle::ShuttingDown
            );
            let second = tokio::spawn(async move { second_client.shutdown().await });

            barrier.release();
            assert_eq!(first.await.unwrap(), ShutdownCompleted);
            assert_eq!(second.await.unwrap(), ShutdownCompleted);
            application
                .snapshots
                .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::Terminated)
                .await
                .expect("terminated snapshot sender closed");
            assert!(matches!(
                application.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Unavailable
            ));
            assert_eq!(
                application.snapshots.borrow().command_status,
                CommandStatus::Idle
            );
            drop(application.runtime);
        }

        #[derive(Clone, Copy)]
        enum ShutdownOrigin {
            Home,
            Edit,
            Production,
        }

        async fn shutdown_from(origin: ShutdownOrigin) {
            let barrier = FakeBarrier::new();
            let (factory, _) = FakeCameraFactory::scripted(
                [
                    FakeCaptureStep::Block(barrier.clone()),
                    FakeCaptureStep::Image(FakeSourceImage {
                        width: 1,
                        height: 1,
                        stride: 3,
                        format: FakePixelFormat::Rgb8,
                        bytes: vec![0, 0, 0],
                    }),
                ],
                false,
            );
            let mut application =
                crate::lifecycle::start_application_with_camera_factory(Arc::new(factory)).await;
            let config = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(config.path(), VALID_EMPTY).unwrap();
            match origin {
                ShutdownOrigin::Home => {}
                ShutdownOrigin::Edit => assert!(matches!(
                    application
                        .client
                        .enter_edit_mode(config.path().into())
                        .await,
                    EnterEditModeResponse::EnteredEditMode(_)
                )),
                ShutdownOrigin::Production => assert!(matches!(
                    application
                        .client
                        .enter_production_mode(config.path().into())
                        .await,
                    EnterProductionModeResponse::EnteredProductionMode(_)
                )),
            }
            let client = application.client.clone();
            let completed = tokio::spawn(async move { client.shutdown().await });
            application
                .snapshots
                .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::ShuttingDown)
                .await
                .expect("shutdown snapshot sender closed");
            assert!(matches!(
                application.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Unavailable
            ));
            barrier.release();
            assert_eq!(completed.await.unwrap(), ShutdownCompleted);
            assert_eq!(
                application.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Terminated
            );
            drop(application.runtime);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_home() {
            shutdown_from(ShutdownOrigin::Home).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_edit_mode() {
            shutdown_from(ShutdownOrigin::Edit).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_production_mode() {
            shutdown_from(ShutdownOrigin::Production).await;
        }

        #[tokio::test]
        async fn shutdown_wait_boundary_discards_late_inspection_events() {
            let (_commands_tx, mut commands) = mpsc::channel(1);
            let (events_tx, mut events) = mpsc::unbounded_channel();
            let (_camera_tx, mut camera) = watch::channel(CameraActorProjection::Stopped);
            let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
            let mut waiters = Vec::new();
            let (release_tx, release_rx) = oneshot::channel::<()>();
            let mut confirmation = Box::pin(async move { release_rx.await.unwrap() });
            let presentation_frame = frame(1);
            let weak_frame = Arc::downgrade(&presentation_frame);
            let metadata = metadata(ModeSessionIdGenerator::new().next(), &presentation_frame);
            events_tx
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata, Arc::clone(&presentation_frame)),
                })
                .unwrap();
            drop(presentation_frame);
            let waiter = tokio::spawn(async move {
                wait_without_deadline(
                    &mut confirmation,
                    &mut commands,
                    &mut events,
                    &mut camera,
                    &mut inspection,
                    &mut waiters,
                    false,
                )
                .await;
            });
            while weak_frame.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
            release_tx.send(()).unwrap();
            waiter.await.unwrap();
        }

        async fn deadline_race(stage: &'static str, confirmation_first: bool) -> (bool, bool) {
            let (_commands_tx, mut commands) = mpsc::channel(1);
            let (_events_tx, mut events) = mpsc::unbounded_channel();
            let (_camera_tx, mut camera_projection) =
                watch::channel(CameraActorProjection::Stopped);
            let (_inspection_tx, mut inspection_projection) =
                watch::channel(InspectionActorProjection::Idle);
            let (completed_tx, completed_rx) = oneshot::channel();
            let mut waiters = vec![completed_tx];
            let task = tokio::spawn(async move {
                if confirmation_first {
                    let mut confirmation = std::future::ready(());
                    wait_with_deadline(
                        &mut confirmation,
                        std::time::Duration::ZERO,
                        stage,
                        &mut commands,
                        &mut events,
                        &mut camera_projection,
                        &mut inspection_projection,
                        &mut waiters,
                        false,
                    )
                    .await;
                    for waiter in waiters {
                        let _ = waiter.send(ShutdownCompleted);
                    }
                } else {
                    let mut confirmation = std::future::pending::<()>();
                    wait_with_deadline(
                        &mut confirmation,
                        std::time::Duration::ZERO,
                        stage,
                        &mut commands,
                        &mut events,
                        &mut camera_projection,
                        &mut inspection_projection,
                        &mut waiters,
                        false,
                    )
                    .await;
                }
            });
            let panicked = task.await.unwrap_err().is_panic();
            (panicked, completed_rx.await.is_ok())
        }

        macro_rules! deadline_race_tests {
            ($confirmation:ident, $deadline:ident, $stage:literal) => {
                #[tokio::test]
                async fn $confirmation() {
                    let (_commands_tx, mut commands) = mpsc::channel(1);
                    let (_events_tx, mut events) = mpsc::unbounded_channel();
                    let (_camera_tx, mut camera) = watch::channel(CameraActorProjection::Stopped);
                    let (_inspection_tx, mut inspection) =
                        watch::channel(InspectionActorProjection::Idle);
                    let mut waiters = Vec::new();
                    let mut confirmation = std::future::ready(());
                    wait_with_deadline(
                        &mut confirmation,
                        std::time::Duration::ZERO,
                        $stage,
                        &mut commands,
                        &mut events,
                        &mut camera,
                        &mut inspection,
                        &mut waiters,
                        false,
                    )
                    .await;
                }

                #[tokio::test]
                async fn $deadline() {
                    let (panicked, shutdown_succeeded) = deadline_race($stage, false).await;
                    assert!(panicked, "deadline-first App Controller task must panic");
                    assert!(
                        !shutdown_succeeded,
                        "fatal shutdown must not complete its waiter"
                    );
                }
            };
        }

        deadline_race_tests!(
            camera_confirmation_precedes_deadline_deterministically,
            camera_deadline_precedes_confirmation_panics_without_completion,
            "camera stop"
        );
        deadline_race_tests!(
            worker_confirmation_precedes_deadline_deterministically,
            worker_deadline_precedes_confirmation_panics_without_completion,
            "inspection worker close"
        );
        deadline_race_tests!(
            actor_confirmation_precedes_deadline_deterministically,
            actor_deadline_precedes_confirmation_panics_without_completion,
            "inspection actor close"
        );
    }
    mod commands {
        use super::*;
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn executing_idle_response_order_and_increasing_sequences() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();

            let client = app.client.clone();
            let response = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing-one.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let first = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            gate.add_permits(1);
            assert!(matches!(
                response.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(
                app.snapshots.borrow_and_update().command_status,
                CommandStatus::Idle
            );

            let client = app.client.clone();
            let response = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing-two.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let second = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            assert!(second > first);
            gate.add_permits(1);
            assert!(matches!(
                response.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn unfinished_command_prevents_fifo_successor_from_starting() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();
            let client = app.client.clone();
            let current = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("scheme.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let client = app.client.clone();
            let queued = tokio::spawn(async move { client.return_home().await });
            tokio::task::yield_now().await;
            assert!(!current.is_finished());
            assert!(!queued.is_finished());
            assert!(matches!(
                app.snapshots.borrow().command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            ));
            current.abort();
            queued.abort();
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod enter_production {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn valid_scheme_is_atomically_committed_before_response() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;

            let response = app
                .client
                .enter_production_mode(file.path().to_path_buf())
                .await;
            let mode_session_id = match response {
                EnterProductionModeResponse::EnteredProductionMode(id) => id,
                response => panic!("expected successful entry, got {response:?}"),
            };
            assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
            assert!(matches!(
                &app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.mode_session_id == mode_session_id && screen.config_path == file.path()
            ));

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn load_failure_keeps_home_and_invalid_mode_does_not_reload() {
            let missing = tempfile::tempdir().unwrap().path().join("missing.json");
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            assert!(matches!(
                app.client.enter_production_mode(missing).await,
                EnterProductionModeResponse::ConfigLoadFailed {
                    phase: crate::scheme::ConfigLoadPhase::Open,
                    ..
                }
            ));
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));

            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            app.client
                .enter_production_mode(file.path().to_path_buf())
                .await;
            std::fs::remove_file(file.path()).unwrap();
            assert!(matches!(
                app.client
                    .enter_production_mode(file.path().to_path_buf())
                    .await,
                EnterProductionModeResponse::InvalidMode(_)
            ));

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod scheme_wait {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn events_are_processed_and_successor_stays_queued_while_loading() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, projection, events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();

            let client = app.client.clone();
            let entering = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            app.snapshots.borrow_and_update();
            let client = app.client.clone();
            let queued = tokio::spawn(async move { client.return_home().await });

            let metadata = crate::inspection::message::InspectionMetadata::new(
                crate::domain::id::InspectionIdGenerator::new().next(),
                crate::domain::id::ModeSessionIdGenerator::new().next(),
                crate::inspection::message::InspectionKind::Production,
                crate::domain::id::FrameIdGenerator::new().next(),
                crate::domain::id::SchemeId::new("scheme").unwrap(),
                1,
                crate::domain::time::UtcTimestamp::new(1, 0).unwrap(),
            );
            events
                .send(InspectionEvent::InspectionTimedOut {
                    metadata: metadata.clone(),
                })
                .unwrap();
            // A filtered timeout intentionally publishes no snapshot. Drive an independently
            // observable projection change to prove the owner remained responsive while loading.
            projection
                .send(InspectionActorProjection::Running(metadata))
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));
            assert!(matches!(
                app.snapshots.borrow().command_status,
                CommandStatus::Executing { .. }
            ));
            assert!(!queued.is_finished());

            gate.add_permits(1);
            assert!(matches!(
                entering.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(queued.await.unwrap(), ReturnHomeResponse::ReturnedHome);

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn scheme_manager_wait_task_panic_is_driver_fatal() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            gate.close();
            let manager =
                SchemeManager::new(Arc::new(OperatorRegistry::formal())).with_load_gate(gate);
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;

            let client = app.client.clone();
            let request = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("unused.json"))
                    .await
            });
            let driver_error = app.completion.await.expect_err("driver must fail fatally");
            assert!(driver_error.is_panic());
            assert!(request.await.unwrap_err().is_panic());

            barrier.release();
            camera.completion.abort();
        }
    }

    mod inspection {
        use super::*;

        pub(super) async fn enter(
            app: &AppControllerClient,
            path: &std::path::Path,
        ) -> ModeSessionId {
            match app.enter_production_mode(path.into()).await {
                EnterProductionModeResponse::EnteredProductionMode(session) => session,
                response => panic!("unexpected response: {response:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn invalid_mode_and_no_frame_never_contact_actor() {
            let (mut app, camera, barrier, _writer, inspection, _projection, _events) =
                recording_controller();
            app.wait_until_running().await;
            assert!(matches!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::InvalidMode(_)
            ));
            assert!(inspection.requests.lock().unwrap().is_empty());

            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            enter(&app.client, file.path()).await;
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::NoFrame
            );
            assert!(inspection.requests.lock().unwrap().is_empty());
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn new_frame_and_config_change_do_not_change_the_accepted_request() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, _projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let session = enter(&app.client, file.path()).await;
            let old_frame = frame(1);
            writer.publish(old_frame.clone());
            let accepted = metadata(session, &old_frame);
            inspection.respond_with(SubmitInspectionResponse::Accepted(accepted.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::InspectionAccepted(accepted.clone())
            );
            let fixed_plan = {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 1);
                assert!(Arc::ptr_eq(&requests[0].frame, &old_frame));
                Arc::clone(&requests[0].plan)
            };
            writer.publish(frame(2));
            std::fs::write(file.path(), b"changed after load").unwrap();
            app.snapshots.borrow_and_update();

            let shown = completed(accepted.clone(), old_frame.clone());
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: shown,
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            let busy = metadata(ModeSessionIdGenerator::new().next(), &old_frame);
            inspection.respond_with(SubmitInspectionResponse::Busy(busy.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::Busy(busy)
            );
            {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 2);
                assert!(Arc::ptr_eq(&requests[0].plan, &fixed_plan));
                assert!(Arc::ptr_eq(&requests[0].frame, &old_frame));
            }
            assert!(
                matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Production(screen) if screen.presentation.is_some())
            );
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod events {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn completed_failed_timeout_home_and_foreign_sessions_are_filtered() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _writer, _inspection, _projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let session = inspection::enter(&app.client, file.path()).await;
            app.snapshots.borrow_and_update();
            let owned = frame(3);
            let current = metadata(session, &owned);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(current.clone(), owned.clone()),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            app.snapshots.borrow_and_update();
            events
                .send(InspectionEvent::InspectionTimedOut {
                    metadata: current.clone(),
                })
                .unwrap();
            let foreign_frame = frame(4);
            let weak_foreign = Arc::downgrade(&foreign_frame);
            let foreign_sessions = ModeSessionIdGenerator::new();
            let _ = foreign_sessions.next();
            let foreign = metadata(foreign_sessions.next(), &foreign_frame);
            events
                .send(InspectionEvent::InspectionFailed {
                    presentation: failed(foreign, foreign_frame),
                })
                .unwrap();
            events
                .send(InspectionEvent::InspectionFailed {
                    presentation: failed(current.clone(), owned.clone()),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(weak_foreign.upgrade().is_none());
            assert!(
                matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Production(screen) if matches!(screen.presentation.as_ref().unwrap().outcome(), InspectionPresentationOutcome::Failed(_)))
            );

            app.client.return_home().await;
            let home_frame = frame(5);
            let weak_home = Arc::downgrade(&home_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(current, home_frame),
                })
                .unwrap();
            let second_file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(second_file.path(), VALID_EMPTY).unwrap();
            let second = inspection::enter(&app.client, second_file.path()).await;
            app.snapshots.borrow_and_update();
            let second_frame = frame(6);
            let second_metadata = metadata(second, &second_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(second_metadata, second_frame),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(weak_home.upgrade().is_none());
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod return_home {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let old = inspection::enter(&app.client, file.path()).await;
            app.snapshots.borrow_and_update();
            let retained_frame = frame(8);
            let retained_weak = Arc::downgrade(&retained_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata(old, &retained_frame), retained_frame),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            let snapshot = app.snapshots.clone();
            let retained_snapshot = Arc::new(Mutex::new(Some(app.snapshots.borrow().clone())));
            let probe_retained_snapshot = retained_snapshot.clone();
            let probe_retained_weak = retained_weak.clone();
            *inspection.cancel_probe.lock().unwrap() = Some(Box::new(move || {
                assert!(matches!(
                    snapshot.borrow().screen,
                    crate::app_controller::snapshot::Screen::Home
                ));
                assert!(probe_retained_weak.upgrade().is_some());
                assert!(matches!(
                    probe_retained_snapshot
                        .lock()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .screen,
                    crate::app_controller::snapshot::Screen::Production(_)
                ));
            }));
            assert_eq!(
                app.client.return_home().await,
                ReturnHomeResponse::ReturnedHome
            );
            retained_snapshot.lock().unwrap().take();
            assert!(retained_weak.upgrade().is_none());
            assert_eq!(&*inspection.cancellations.lock().unwrap(), &[old]);
            app.client.return_home().await;
            assert_eq!(inspection.cancellations.lock().unwrap().len(), 1);

            // A reliable old-session event arriving after Home must not recreate its result.
            let late_frame = frame(9);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata(old, &late_frame), late_frame),
                })
                .unwrap();

            let second = inspection::enter(&app.client, file.path()).await;
            assert!(matches!(
                &app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.presentation.is_none()
            ));
            app.snapshots.borrow_and_update();
            let old_metadata = metadata(old, &frame(7));
            projection
                .send(InspectionActorProjection::Cancelling(
                    old_metadata.clone(),
                    crate::inspection::message::CancellationReason::ReturnHome,
                ))
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(
                matches!(&app.snapshots.borrow().inspection_status, crate::app_controller::snapshot::InspectionStatus::BusyWithPreviousSession { metadata, .. } if metadata.mode_session_id() == old && second != old)
            );
            let new_frame = frame(10);
            writer.publish(new_frame);
            inspection.respond_with(SubmitInspectionResponse::Busy(old_metadata.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::Busy(old_metadata)
            );
            app.snapshots.borrow_and_update();
            projection.send(InspectionActorProjection::Idle).unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(matches!(
                app.snapshots.borrow().inspection_status,
                crate::app_controller::snapshot::InspectionStatus::Idle
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod enter_edit {
        use super::*;

        pub(super) async fn enter(
            app: &AppControllerClient,
            path: &std::path::Path,
        ) -> ModeSessionId {
            match app.enter_edit_mode(path.into()).await {
                EnterEditModeResponse::EnteredEditMode(session) => session,
                response => panic!("unexpected response: {response:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn edit_entry_and_modify_use_complete_versioned_snapshots() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            let session = enter(&app.client, file.path()).await;
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.mode_session_id == session && edit.draft.draft_version == 0 && edit.draft.stages.is_empty()));
            assert_eq!(
                app.client
                    .modify_draft(9, DraftMutation::SetName("ignored".into()))
                    .await,
                ModifyDraftResponse::DraftVersionConflict {
                    expected: 9,
                    actual: 0
                }
            );
            assert_eq!(
                app.client
                    .modify_draft(0, DraftMutation::SetName("Edited".into()))
                    .await,
                ModifyDraftResponse::DraftModified(1)
            );
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.draft_version == 1 && edit.draft.name == "Edited"));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod validate_draft {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn invalid_draft_can_be_repaired_and_saved_without_partial_commit() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            enter_edit::enter(&app.client, file.path()).await;
            let dangling = crate::scheme::DecisionRule::Expression(
                crate::scheme::Expression::StageOutputRef {
                    stage_id: crate::domain::id::StageId::new("missing").unwrap(),
                    field_id: crate::domain::id::DecisionFieldId::new("matched").unwrap(),
                },
            );
            assert_eq!(
                app.client
                    .modify_draft(0, DraftMutation::SetDecisionRule(dangling))
                    .await,
                ModifyDraftResponse::DraftModified(1)
            );
            assert!(matches!(
                app.client.validate_draft().await,
                ValidateDraftResponse::ConfigInvalid { .. }
            ));
            assert!(matches!(
                app.client.save_draft().await,
                SaveDraftResponse::ConfigInvalid { .. }
            ));
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.revision == 1 && edit.draft.draft_version == 1));
            assert_eq!(
                app.client
                    .modify_draft(
                        1,
                        DraftMutation::SetDecisionRule(crate::scheme::DecisionRule::AlwaysPass)
                    )
                    .await,
                ModifyDraftResponse::DraftModified(2)
            );
            assert_eq!(
                app.client.validate_draft().await,
                ValidateDraftResponse::DraftValid
            );
            assert!(matches!(
                app.client.save_draft().await,
                SaveDraftResponse::DraftSaved {
                    revision: 2,
                    draft_version: 3,
                    ..
                }
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }

    mod test_inspection {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn test_request_uses_test_kind_and_actor_decides_busy() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, _projection, _events) =
                recording_controller();
            app.wait_until_running().await;
            let session = enter_edit::enter(&app.client, file.path()).await;
            let current_frame = frame(12);
            writer.publish(current_frame.clone());
            let active = crate::inspection::message::InspectionMetadata::new(
                InspectionIdGenerator::new().next(),
                session,
                InspectionKind::Test,
                current_frame.frame_id(),
                SchemeId::new("empty_production").unwrap(),
                1,
                UtcTimestamp::new(2, 0).unwrap(),
            );
            inspection.respond_with(SubmitInspectionResponse::Busy(active.clone()));
            assert_eq!(
                app.client.start_test_inspection().await,
                StartTestInspectionResponse::Busy(active)
            );
            {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 1);
                assert_eq!(requests[0].inspection_kind, InspectionKind::Test);
                assert_eq!(requests[0].mode_session_id, session);
            }
            assert_eq!(
                app.client.return_home().await,
                ReturnHomeResponse::ReturnedHome
            );
            assert_eq!(&*inspection.cancellations.lock().unwrap(), &[session]);
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
    }
}
