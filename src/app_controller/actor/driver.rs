//! Application driver: the serialized foreground-command loop and shutdown path.

use super::*;

use super::super::message::AppCommandKind;
use super::super::state::{EditMode, Home, ProductionMode};
use crate::camera::message::{StartCameraResponse, StopCameraResponse};
use crate::domain::id::CommandSeqGenerator;
use crate::inspection::message::{CancelCurrentForShutdown, CancelCurrentForShutdownResponse};

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_driver(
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
                            respond.send(EnterEditModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterEditMode, app_state.mode(), AppMode::Home))).expect("EnterEditMode requester dropped response");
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
                            respond.send(EnterProductionModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterProductionMode, app_state.mode(), AppMode::Home))).expect("EnterProductionMode requester dropped response");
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
                            ModifyDraftResponse::InvalidMode(invalid_mode(AppCommandKind::ModifyDraft, app_state.mode(), AppMode::EditMode))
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
                            respond.send(ValidateDraftResponse::InvalidMode(invalid_mode(AppCommandKind::ValidateDraft, app_state.mode(), AppMode::EditMode))).expect("ValidateDraft requester dropped response");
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
                            respond.send(SaveDraftResponse::InvalidMode(invalid_mode(AppCommandKind::SaveDraft, app_state.mode(), AppMode::EditMode))).expect("SaveDraft requester dropped response");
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
                            respond.send(StartTestInspectionResponse::InvalidMode(invalid_mode(AppCommandKind::StartTestInspection, app_state.mode(), AppMode::EditMode))).expect("StartTestInspection requester dropped response");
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
                            StartProductionInspectionResponse::InvalidMode(invalid_mode(AppCommandKind::StartProductionInspection, app_state.mode(), AppMode::ProductionMode))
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

pub(super) async fn run_shutdown(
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

pub(super) async fn wait_with_deadline<T>(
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
pub(super) async fn wait_without_deadline<T>(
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

pub(super) fn reject_during_shutdown(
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
