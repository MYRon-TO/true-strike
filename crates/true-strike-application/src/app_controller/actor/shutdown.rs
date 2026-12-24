//! Strict, single-owner graceful shutdown coordination.

use super::*;

use crate::inspection::message::{CancelCurrentForShutdown, CancelCurrentForShutdownResponse};
use tracing::{error, info};

#[cfg(any(test, feature = "test-support"))]
fn record_stage(
    receipts: &Option<mpsc::UnboundedSender<super::ShutdownStage>>,
    stage: super::ShutdownStage,
) {
    if let Some(receipts) = receipts {
        receipts
            .send(stage)
            .expect("shutdown stage receiver dropped");
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_shutdown(
    mut cameras: Sessions,
    mut store: ChannelFrameStore,
    status: watch::Sender<CameraProjection>,
    timings: Timings,
    mut commands: mpsc::Receiver<Command>,
    mut camera_projection: watch::Receiver<CameraProjection>,
    mut inspection_projection: watch::Receiver<InspectionActorProjection>,
    mut inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    snapshots: watch::Sender<AppViewSnapshot>,
    app_state: AppState,
    shutdown: AppControllerShutdownDependencies,
    first_waiter: oneshot::Sender<ShutdownCompleted>,
) {
    #[cfg(any(test, feature = "test-support"))]
    let stage_receipts = shutdown.stage_receipts.clone();
    cameras.end_pairing(&mut store, &status);
    publish_shutdown_snapshot(&snapshots, &camera_projection, &inspection_projection);
    timings.cancel("Shutdown");
    info!("shutdown: ShuttingDown committed");
    let mut waiters = vec![first_waiter];

    if cameras.has_stops() {
        let stop = cameras.stop_all(status.clone());
        tokio::pin!(stop);
        wait_with_deadline(
            &mut stop,
            shutdown.camera_stop_deadline,
            "camera stop",
            &mut commands,
            &mut inspection_events,
            &mut camera_projection,
            &mut inspection_projection,
            &snapshots,
            &mut waiters,
            false,
        )
        .await;
        publish_shutdown_snapshot(&snapshots, &camera_projection, &inspection_projection);
        info!("shutdown: camera stopped");
        #[cfg(any(test, feature = "test-support"))]
        record_stage(&stage_receipts, super::ShutdownStage::CameraStopped);
    }

    let inspection_for_cancel = shutdown.inspection_client.clone();
    info!("shutdown: inspection cancellation requested");
    let cancel = inspection_for_cancel.cancel_current_for_shutdown(CancelCurrentForShutdown);
    tokio::pin!(cancel);
    let cancel_response = wait_without_deadline(
        &mut cancel,
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &snapshots,
        &mut waiters,
        false,
    )
    .await;
    assert!(matches!(
        cancel_response,
        CancelCurrentForShutdownResponse::InspectionBecameIdle(_)
    ));
    info!("shutdown: inspection became idle");
    #[cfg(any(test, feature = "test-support"))]
    record_stage(&stage_receipts, super::ShutdownStage::InspectionIdle);

    info!("shutdown: inspection worker close requested");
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
        &snapshots,
        &mut waiters,
        false,
    )
    .await
    .unwrap_or_else(|error| panic!("inspection worker close failed: {error}"));
    info!("shutdown: inspection worker closed");
    #[cfg(any(test, feature = "test-support"))]
    record_stage(&stage_receipts, super::ShutdownStage::WorkerClosed);

    let inspection_for_close = shutdown.inspection_client.clone();
    info!("shutdown: inspection actor close requested");
    let actor_close = async {
        inspection_for_close.close().await;
        shutdown
            .inspection_driver
            .await
            .expect("inspection actor driver panicked or was cancelled");
    };
    tokio::pin!(actor_close);
    wait_with_deadline(
        &mut actor_close,
        shutdown.actor_close_deadline,
        "inspection actor close",
        &mut commands,
        &mut inspection_events,
        &mut camera_projection,
        &mut inspection_projection,
        &snapshots,
        &mut waiters,
        true,
    )
    .await;
    info!("shutdown: inspection actor closed");
    info!("shutdown: camera actor close requested");
    {
        let camera_finish = cameras.finish();
        tokio::pin!(camera_finish);
        wait_with_deadline(
            &mut camera_finish,
            shutdown.actor_close_deadline,
            "camera actor close",
            &mut commands,
            &mut inspection_events,
            &mut camera_projection,
            &mut inspection_projection,
            &snapshots,
            &mut waiters,
            true,
        )
        .await;
    }
    info!("shutdown: camera actors closed");
    #[cfg(any(test, feature = "test-support"))]
    record_stage(&stage_receipts, super::ShutdownStage::ActorClosed);

    drop(app_state);
    store.commit(Default::default());
    #[cfg(any(test, feature = "test-support"))]
    record_stage(&stage_receipts, super::ShutdownStage::StoreCleared);
    drop(shutdown.inspection_client);
    drop(inspection_projection);
    drop(inspection_events);

    commands.close();
    while let Some(command) = commands.recv().await {
        reject_during_shutdown(Some(command), &mut waiters);
    }
    snapshots.send_replace(compose_snapshot(
        ApplicationLifecycle::Terminated,
        None,
        CameraStatus::new(),
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
        &crate::application::presentation::OperatorPresentationRegistry::default(),
    ));
    for waiter in waiters {
        waiter
            .send(ShutdownCompleted)
            .unwrap_or_else(|_| panic!("Shutdown requester dropped response"));
    }
    info!("shutdown: Terminated committed, ShutdownCompleted");
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn wait_with_deadline<T>(
    future: &mut (impl Future<Output = T> + Unpin),
    deadline: std::time::Duration,
    stage: &'static str,
    commands: &mut mpsc::Receiver<Command>,
    events: &mut mpsc::UnboundedReceiver<InspectionEvent>,
    camera_projection: &mut watch::Receiver<CameraProjection>,
    inspection_projection: &mut watch::Receiver<InspectionActorProjection>,
    snapshots: &watch::Sender<AppViewSnapshot>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
    allow_inspection_close: bool,
) -> T {
    let elapsed = tokio::time::sleep(deadline);
    tokio::pin!(elapsed);
    loop {
        tokio::select! {
            biased;
            result = &mut *future => return result,
            () = &mut elapsed => {
                error!("shutdown: {stage} deadline elapsed before reliable confirmation");
                panic!("{stage} deadline elapsed before reliable confirmation")
            },
            command = commands.recv() => reject_during_shutdown(command, waiters),
            event = events.recv(), if !allow_inspection_close => { drop(event.expect("inspection event channel closed before actor close")); },
            changed = camera_projection.changed() => {
                changed.expect("camera projection closed before camera shutdown release");
                publish_shutdown_snapshot(snapshots, camera_projection, inspection_projection);
            },
            changed = inspection_projection.changed(), if !allow_inspection_close => {
                changed.expect("inspection projection closed before actor close");
                publish_shutdown_snapshot(snapshots, camera_projection, inspection_projection);
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn wait_without_deadline<T>(
    future: &mut (impl Future<Output = T> + Unpin),
    commands: &mut mpsc::Receiver<Command>,
    events: &mut mpsc::UnboundedReceiver<InspectionEvent>,
    camera_projection: &mut watch::Receiver<CameraProjection>,
    inspection_projection: &mut watch::Receiver<InspectionActorProjection>,
    snapshots: &watch::Sender<AppViewSnapshot>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
    allow_channel_close: bool,
) -> T {
    loop {
        tokio::select! {
            result = &mut *future => return result,
            command = commands.recv() => reject_during_shutdown(command, waiters),
            event = events.recv(), if !allow_channel_close => { drop(event.expect("inspection event channel closed before actor close")); },
            changed = camera_projection.changed(), if !allow_channel_close => {
                changed.expect("camera projection closed before shutdown release");
                publish_shutdown_snapshot(snapshots, camera_projection, inspection_projection);
            },
            changed = inspection_projection.changed(), if !allow_channel_close => {
                changed.expect("inspection projection closed before actor close");
                publish_shutdown_snapshot(snapshots, camera_projection, inspection_projection);
            },
        }
    }
}

fn publish_shutdown_snapshot(
    snapshots: &watch::Sender<AppViewSnapshot>,
    camera_projection: &watch::Receiver<CameraProjection>,
    inspection_projection: &watch::Receiver<InspectionActorProjection>,
) {
    snapshots.send_replace(compose_snapshot(
        ApplicationLifecycle::ShuttingDown,
        None,
        camera_projection.borrow().channels.clone(),
        &inspection_projection.borrow(),
        CommandStatus::Idle,
        &crate::application::presentation::OperatorPresentationRegistry::default(),
    ));
}

pub(super) fn reject_during_shutdown(
    command: Option<Command>,
    waiters: &mut Vec<oneshot::Sender<ShutdownCompleted>>,
) {
    let started = std::time::Instant::now();
    let command = command.expect("app controller command mailbox closed during shutdown");
    match command {
        Command::BeginPairing { respond, .. } => respond
            .send(BeginPairingResponse::ShuttingDown)
            .expect("BeginPairing requester dropped response"),
        Command::StartDevicePreview { respond, .. } => respond
            .send(StartDevicePreviewResponse::ShuttingDown)
            .expect("StartDevicePreview requester dropped response"),
        Command::StopDevicePreview { respond, .. } => respond
            .send(StopDevicePreviewResponse::ShuttingDown)
            .expect("StopDevicePreview requester dropped response"),
        Command::CancelPairing { respond, .. } => respond
            .send(CancelPairingResponse::ShuttingDown)
            .expect("CancelPairing requester dropped response"),
        Command::ConfirmColorForInsert { respond, .. } => respond
            .send(Err(
                crate::application::editing::AuthoringConfirmationFailure::ShuttingDown,
            ))
            .expect("ConfirmColorForInsert requester dropped response"),
        Command::CancelAuthoring { respond, .. } => respond
            .send(false)
            .expect("CancelAuthoring requester dropped response"),
        Command::Shutdown(respond) => waiters.push(respond),
        Command::ListSchemeChannels { respond, .. } => respond
            .send(ListSchemeChannelsResponse::ShuttingDown)
            .expect("ListSchemeChannels requester dropped response"),
        Command::ApplyEditBindings { respond, .. } => respond
            .send(ApplyEditBindingsResponse::ShuttingDown)
            .expect("ApplyEditBindings requester dropped response"),
        Command::EnterEditMode { respond, .. } => respond
            .send(EnterEditModeResponse::ShuttingDown)
            .expect("EnterEditMode requester dropped response"),
        Command::EnterProductionMode { respond, .. } => respond
            .send(EnterProductionModeResponse::ShuttingDown)
            .expect("EnterProductionMode requester dropped response"),
        Command::ModifyDraft { respond, .. } => respond
            .send(ModifyDraftResponse::ShuttingDown)
            .expect("ModifyDraft requester dropped response"),
        Command::ExtractColorTarget { respond, .. } => respond
            .send(ExtractColorTargetResponse::ShuttingDown)
            .expect("ExtractColorTarget requester dropped response"),
        Command::ExtractShapeTemplate { respond, .. } => respond
            .send(ExtractShapeTemplateResponse::ShuttingDown)
            .expect("ExtractShapeTemplate requester dropped response"),
        Command::ValidateDraft(respond) => respond
            .send(ValidateDraftResponse::ShuttingDown)
            .expect("ValidateDraft requester dropped response"),
        Command::SaveDraft(respond) => respond
            .send(SaveDraftResponse::ShuttingDown)
            .expect("SaveDraft requester dropped response"),
        Command::StartTestInspection(scope, respond) => {
            RequestTimer::test(started, scope).reject(None, "ShuttingDown");
            respond
                .send(StartTestInspectionResponse::ShuttingDown)
                .expect("StartTestInspection requester dropped response");
        }
        Command::StartProductionInspection(respond) => {
            RequestTimer::production(started).reject(None, "ShuttingDown");
            respond
                .send(StartProductionInspectionResponse::ShuttingDown)
                .expect("StartProductionInspection requester dropped response");
        }
        Command::ReturnHome(respond) => respond
            .send(ReturnHomeResponse::ShuttingDown)
            .expect("ReturnHome requester dropped response"),
    }
}
