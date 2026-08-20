//! Serialized application lifecycle owner and reliable foreground-command boundary.

use std::path::PathBuf;

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        actor::CameraActorClient,
        message::{CameraActorProjection, StartCameraResponse},
    },
    domain::id::CommandSeqGenerator,
    inspection::message::{InspectionActorProjection, InspectionEvent},
};

use super::{
    message::{
        EnterProductionModeResponse, InvalidMode, ReturnHomeResponse,
        StartProductionInspectionResponse,
    },
    snapshot::{AppViewSnapshot, CommandStatus, ForegroundOperation, compose_snapshot},
    state::{AppMode, AppState, ApplicationLifecycle, Home},
};

const COMMAND_MAILBOX_CAPACITY: usize = 16;

enum Command {
    EnterProductionMode(PathBuf, oneshot::Sender<EnterProductionModeResponse>),
    StartProductionInspection(oneshot::Sender<StartProductionInspectionResponse>),
    ReturnHome(oneshot::Sender<ReturnHomeResponse>),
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

async fn run_driver(
    camera: CameraActorClient,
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
    let app_state = AppState::Home(Home);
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
    let mut pending_enter: Option<(PathBuf, oneshot::Sender<EnterProductionModeResponse>)> = None;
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
                        // Step 4 will start the state-outside preparation and complete this
                        // reliable response. Keeping it current here proves that queued commands
                        // cannot overtake an unfinished foreground command.
                        pending_enter = Some((path, respond));
                    }
                    Command::StartProductionInspection(respond) => {
                        let result = StartProductionInspectionResponse::InvalidMode(InvalidMode {
                            command: super::message::AppCommandKind::StartProductionInspection,
                            actual: AppMode::Home,
                            expected: AppMode::ProductionMode,
                        });
                        command_status = CommandStatus::Idle;
                        publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                        respond.send(result).expect("StartProductionInspection requester dropped response");
                    }
                    Command::ReturnHome(respond) => {
                        command_status = CommandStatus::Idle;
                        publish(&snapshots, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                        respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                    }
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
                event.expect("inspection event channel closed unexpectedly");
                // Event-to-domain handling is deliberately introduced by step 5.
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
    use std::sync::Arc;

    use super::*;
    use crate::{
        camera::{
            actor::spawn_camera_actor,
            fake::{FakeBarrier, FakeCameraFactory, FakeCaptureStep},
        },
        domain::{id::FrameIdGenerator, time::SystemUtcClock},
        frame_store::latest_frame_store,
    };

    fn controller() -> (
        AppController,
        crate::camera::actor::CameraActor,
        FakeBarrier,
        watch::Sender<InspectionActorProjection>,
        mpsc::UnboundedSender<InspectionEvent>,
    ) {
        let barrier = FakeBarrier::new();
        let (factory, _) =
            FakeCameraFactory::scripted([FakeCaptureStep::Block(barrier.clone())], false);
        let (writer, _) = latest_frame_store();
        let camera = spawn_camera_actor(
            writer,
            Arc::new(factory),
            Arc::new(SystemUtcClock),
            FrameIdGenerator::new(),
        );
        let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let controller = spawn_app_controller(camera.client.clone(), projection_rx, events_rx);
        (controller, camera, barrier, projection_tx, events_tx)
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
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();
            let client = app.client.clone();
            let response = tokio::spawn(async move { client.start_production_inspection().await });
            app.snapshots.changed().await.unwrap();
            let first = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            assert!(matches!(
                response.await.unwrap(),
                StartProductionInspectionResponse::InvalidMode(_)
            ));
            assert_eq!(
                app.snapshots.borrow_and_update().command_status,
                CommandStatus::Idle
            );

            let client = app.client.clone();
            let response = tokio::spawn(async move { client.return_home().await });
            app.snapshots.changed().await.unwrap();
            let second = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            assert!(second > first);
            assert_eq!(response.await.unwrap(), ReturnHomeResponse::ReturnedHome);
            assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn unfinished_command_prevents_fifo_successor_from_starting() {
            let (mut app, camera, barrier, _projection, _events) = controller();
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
}
