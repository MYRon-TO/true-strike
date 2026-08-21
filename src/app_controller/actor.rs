//! Serialized application lifecycle owner and reliable foreground-command boundary.

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        actor::CameraActorClient,
        message::{CameraActorProjection, StartCameraResponse},
    },
    domain::id::{CommandSeq, CommandSeqGenerator, ModeSessionIdGenerator},
    frame_store::LatestFrameReader,
    inspection::{
        actor::InspectionActorClient,
        message::{
            CancelInspectionForSession, InspectionActorProjection, InspectionEvent, InspectionKind,
            SubmitInspection, SubmitInspectionResponse,
        },
    },
    scheme::{AppCommandError, LoadedProductionScheme, SchemeManager},
};

use super::{
    message::{
        EnterProductionModeResponse, InvalidMode, ReturnHomeResponse,
        StartProductionInspectionResponse,
    },
    snapshot::{AppViewSnapshot, CommandStatus, ForegroundOperation, compose_snapshot},
    state::{AppMode, AppState, ApplicationLifecycle, Home, ProductionMode},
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

enum Command {
    EnterProductionMode(PathBuf, oneshot::Sender<EnterProductionModeResponse>),
    StartProductionInspection(oneshot::Sender<StartProductionInspectionResponse>),
    ReturnHome(oneshot::Sender<ReturnHomeResponse>),
}

#[derive(Debug)]
enum InternalMessage {
    SchemeLoaded {
        command_seq: CommandSeq,
        result: Result<LoadedProductionScheme, AppCommandError>,
    },
}

struct PendingEnter {
    command_seq: CommandSeq,
    respond: oneshot::Sender<EnterProductionModeResponse>,
}

/// Cloneable reliable command boundary for the application controller.
#[derive(Clone)]
pub struct AppControllerClient {
    mailbox: mpsc::Sender<Command>,
}

impl AppControllerClient {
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
pub fn spawn_app_controller(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: InspectionActorClient,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
) -> AppController {
    spawn_app_controller_with_commands(
        camera,
        scheme_manager,
        latest_frame,
        Arc::new(inspection),
        inspection_projection,
        inspection_events,
    )
}

fn spawn_app_controller_with_commands(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: Arc<dyn InspectionCommands>,
    inspection_projection: watch::Receiver<InspectionActorProjection>,
    inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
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
) {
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
    let mut pending_enter: Option<PendingEnter> = None;
    let mut scheme_load_task: Option<JoinHandle<InternalMessage>> = None;
    loop {
        tokio::select! {
            command = commands.recv(), if pending_enter.is_none() => {
                let command = command.expect("app controller command mailbox closed unexpectedly");
                let (operation, command_seq) = (operation(&command), command_sequences.next());
                command_status = CommandStatus::Executing { command_seq, operation };
                publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                tokio::task::yield_now().await;

                // Step 3 establishes dispatch and ordering only. These are the complete guards whose
                // business operations do not begin until their approved later steps.
                match command {
                    Command::EnterProductionMode(path, respond) => {
                        if lifecycle != ApplicationLifecycle::Running || app_state.mode() != AppMode::Home {
                            let result = EnterProductionModeResponse::InvalidMode(InvalidMode {
                                command: super::message::AppCommandKind::EnterProductionMode,
                                actual: app_state.mode(),
                                expected: AppMode::Home,
                            });
                            command_status = CommandStatus::Idle;
                            publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                            respond.send(result).expect("EnterProductionMode requester dropped response");
                        } else {
                            pending_enter = Some(PendingEnter { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_load_task = Some(tokio::spawn(async move {
                                let result = manager.load_for_production(path).await;
                                InternalMessage::SchemeLoaded { command_seq, result }
                            }));
                        }
                    }
                    Command::StartProductionInspection(respond) => {
                        let result = if lifecycle != ApplicationLifecycle::Running {
                            StartProductionInspectionResponse::InvalidMode(InvalidMode {
                                command: super::message::AppCommandKind::StartProductionInspection,
                                actual: app_state.mode(),
                                expected: AppMode::ProductionMode,
                            })
                        } else if let AppState::ProductionMode(production) = &app_state {
                            let mode_session_id = production.mode_session_id;
                            let plan = Arc::clone(&production.production_plan);
                            if let Some(frame) = latest_frame.latest() {
                                match inspection.submit(SubmitInspection {
                                    mode_session_id,
                                    inspection_kind: InspectionKind::Production,
                                    frame,
                                    plan,
                                }).await {
                                    SubmitInspectionResponse::Accepted(metadata) => StartProductionInspectionResponse::InspectionAccepted(metadata),
                                    SubmitInspectionResponse::Busy(metadata) => StartProductionInspectionResponse::Busy(metadata),
                                }
                            } else {
                                StartProductionInspectionResponse::NoFrame
                            }
                        } else {
                            StartProductionInspectionResponse::InvalidMode(InvalidMode {
                                command: super::message::AppCommandKind::StartProductionInspection,
                                actual: app_state.mode(),
                                expected: AppMode::ProductionMode,
                            })
                        };
                        command_status = CommandStatus::Idle;
                        publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                        respond.send(result).expect("StartProductionInspection requester dropped response");
                    }
                    Command::ReturnHome(respond) => {
                        let closed_session = match &app_state {
                            AppState::Home(_) => None,
                            AppState::EditMode(edit) => Some(edit.mode_session_id),
                            AppState::ProductionMode(production) => Some(production.mode_session_id),
                        };
                        if let Some(mode_session_id) = closed_session {
                            app_state = AppState::Home(Home);
                            publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                            inspection.cancel_for_session(CancelInspectionForSession { mode_session_id });
                        }
                        command_status = CommandStatus::Idle;
                        publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                        respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                    }
                }
            }
            completion = async {
                scheme_load_task
                    .as_mut()
                    .expect("guarded Scheme Manager task missing")
                    .await
            }, if scheme_load_task.is_some() => {
                let message = completion.unwrap_or_else(|error| {
                    panic!("Scheme Manager waiting task failed: {error}")
                });
                scheme_load_task.take();
                let InternalMessage::SchemeLoaded { command_seq, result } = message;
                let pending = pending_enter.take().expect("Scheme Manager completion without current command");
                assert_eq!(pending.command_seq, command_seq, "Scheme Manager completion generation mismatch");
                let response = match result {
                    Ok(loaded) => {
                        let mode_session_id = mode_sessions.next();
                        app_state = AppState::ProductionMode(ProductionMode {
                            mode_session_id,
                            config_path: loaded.config_path,
                            loaded_config: loaded.config,
                            production_plan: loaded.plan,
                            presentation: None,
                        });
                        EnterProductionModeResponse::EnteredProductionMode(mode_session_id)
                    }
                    Err(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic }) => {
                        EnterProductionModeResponse::ConfigLoadFailed { config_path, phase, diagnostic }
                    }
                    Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => {
                        EnterProductionModeResponse::ConfigInvalid { location, code, diagnostic }
                    }
                    Err(AppCommandError::ConfigSaveFailed { .. }) => {
                        panic!("Scheme Manager returned an unrelated save error")
                    }
                };
                command_status = CommandStatus::Idle;
                publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                pending.respond.send(response).expect("EnterProductionMode requester dropped response");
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
                if lifecycle == ApplicationLifecycle::Running
                    && let (Some(presentation), AppState::ProductionMode(production)) =
                        (presentation, &mut app_state)
                    && presentation.metadata().mode_session_id() == production.mode_session_id
                {
                    production.presentation = Some(Arc::new(presentation));
                    publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                }
            }
        }
    }
}

const fn operation(command: &Command) -> ForegroundOperation {
    match command {
        Command::EnterProductionMode(_, _) => ForegroundOperation::EnteringProductionMode,
        Command::StartProductionInspection(_) => ForegroundOperation::StartingProductionInspection,
        Command::ReturnHome(_) => ForegroundOperation::ReturningHome,
    }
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
            fake::{FakeBarrier, FakeCameraFactory, FakeCaptureStep},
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
}
