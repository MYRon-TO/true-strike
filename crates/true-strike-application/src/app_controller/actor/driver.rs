//! Application driver: the serialized foreground-command loop and shutdown path.

use super::*;

use super::super::message::AppCommandKind;
use super::super::snapshot::InspectionSource;
use super::super::state::{EditMode, Home, ProductionMode};
use super::sessions::prepare_production_mode;
use super::shutdown::run_shutdown;
use crate::domain::id::CommandSeqGenerator;
use tracing::info;

#[path = "driver_responses.rs"]
mod driver_responses;

pub(super) use driver_responses::background_completion;
use driver_responses::increment_version;
#[cfg(test)]
#[allow(unused_imports)]
pub(super) use driver_responses::{shape_completion_response, shape_response};

fn save_versions(revision: u64, draft_version: u64) -> impl FnOnce() -> (u64, u64) {
    move || {
        (
            increment_version(revision, "scheme revision exhausted"),
            increment_version(draft_version, "draft_version exhausted"),
        )
    }
}

fn wait_previews(command_seq: CommandSeq, stops: sessions::Stops) -> JoinHandle<InternalMessage> {
    tokio::spawn(async move {
        sessions::wait_stops(stops).await;
        InternalMessage::PreviewsStopped { command_seq }
    })
}

#[derive(Debug)]
enum PinError {
    Unavailable(CameraUnavailable),
    NoFrame(ChannelId),
}

fn prepare_inspection(
    sessions: &Sessions,
    status: &watch::Sender<CameraProjection>,
    mode_session_id: crate::domain::id::ModeSessionId,
    inspection_kind: InspectionKind,
    plan: InspectionTaskPlan,
) -> Result<SubmitInspection, PinError> {
    let scope = match &plan {
        InspectionTaskPlan::Channel(channel) => {
            InspectionScope::Channel(channel.channel_id().clone())
        }
        InspectionTaskPlan::Workpiece(_) => InspectionScope::Workpiece,
    };
    let frame_set = pin_frames(
        plan.channels().iter().map(|channel| channel.channel_id()),
        |id| {
            sessions.reader(id).ok_or_else(|| {
                // Retirement removes the reader but retains the interruption in this mode.
                use crate::camera::CameraStopReason::CaptureInterrupted;
                match status.borrow().channels.get(id).map(|c| c.actor) {
                    Some(
                        CameraActorProjection::Stopping(CaptureInterrupted)
                        | CameraActorProjection::Stopped(CaptureInterrupted),
                    ) => CameraUnavailableReason::CaptureInterrupted,
                    _ => CameraUnavailableReason::NotOpened,
                }
            })
        },
    )?;
    Ok(SubmitInspection {
        mode_session_id,
        inspection_kind,
        scope,
        frame_set,
        plan,
    })
}

fn pin_frames<'a, 'r>(
    channels: impl Iterator<Item = &'a ChannelId>,
    mut reader: impl FnMut(&ChannelId) -> Result<&'r LatestFrameReader, CameraUnavailableReason>,
) -> Result<crate::domain::frame::FrameSet, PinError> {
    let mut frames = Vec::new();
    for id in channels {
        let unavailable = |reason| {
            PinError::Unavailable(CameraUnavailable {
                channel_id: id.clone(),
                reason,
            })
        };
        let frame = reader(id)
            .map_err(unavailable)?
            .try_latest()
            .map_err(|_| unavailable(CameraUnavailableReason::CaptureInterrupted))?
            .ok_or_else(|| PinError::NoFrame(id.clone()))?;
        frames.push((id.clone(), frame));
    }
    Ok(crate::domain::frame::FrameSet::new(frames).expect("duplicate channel in validated plan"))
}

fn shape_failure_response(
    error: crate::application::authoring::ShapeExtractionFailure,
) -> ExtractShapeTemplateResponse {
    use crate::application::authoring::ShapeExtractionFailure;
    match error {
        ShapeExtractionFailure::InvalidRoiEdge
        | ShapeExtractionFailure::RoiEdgeOutOfBounds
        | ShapeExtractionFailure::EmptyRasterizedRoi => ExtractShapeTemplateResponse::InvalidRoi,
        ShapeExtractionFailure::InvalidThresholds => {
            ExtractShapeTemplateResponse::InvalidThresholds
        }
        ShapeExtractionFailure::NoEdges => ExtractShapeTemplateResponse::NoEdges,
        ShapeExtractionFailure::TooFewEdges | ShapeExtractionFailure::TemplateTooFewEdgePoints => {
            ExtractShapeTemplateResponse::TooFewEdges
        }
        ShapeExtractionFailure::TooManyEdges => ExtractShapeTemplateResponse::TooManyEdges,
        ShapeExtractionFailure::DimensionsExceeded
        | ShapeExtractionFailure::ArithmeticOverflow
        | ShapeExtractionFailure::CoordinateOutOfBounds
        | ShapeExtractionFailure::TemplateInvalidWidth
        | ShapeExtractionFailure::TemplateInvalidHeight
        | ShapeExtractionFailure::TemplatePixelCountExceeded
        | ShapeExtractionFailure::TemplateTooManyEdgePoints
        | ShapeExtractionFailure::TemplatePointOutOfBounds => {
            ExtractShapeTemplateResponse::ResourceLimitExceeded
        }
        ShapeExtractionFailure::TemplatePointsNotStrictlyOrdered
        | ShapeExtractionFailure::TemplateIntegrityMismatch => {
            ExtractShapeTemplateResponse::ExtractionFailed
        }
    }
}

fn stage_channel<'a>(
    edit: &'a EditMode,
    stage_id: &crate::domain::id::StageId,
) -> Option<&'a ChannelId> {
    edit.draft_config
        .channels
        .iter()
        .find(|channel| {
            channel
                .stages
                .iter()
                .any(|stage| &stage.stage_id == stage_id)
        })
        .map(|channel| &channel.channel_id)
}

#[allow(clippy::result_large_err)]
fn prepare_color_request(
    authoring: &dyn AuthoringService,
    edit: &EditMode,
    source: &ColorExtractionSource,
    latest_frame: &crate::frame_store::ChannelFrameReader,
) -> Result<
    (
        AuthoringContext,
        crate::application::authoring::PreparedColorAuthoring,
    ),
    ExtractColorTargetResponse,
> {
    let channel_id = match source {
        ColorExtractionSource::ExistingStage { stage_id } => stage_channel(edit, stage_id)
            .ok_or_else(|| ExtractColorTargetResponse::StageNotFound(stage_id.clone()))?,
        ColorExtractionSource::NewStage { channel_id, .. } => channel_id,
    };
    let prepared = match authoring.prepare_color(&edit.draft_config, source) {
        Ok(prepared) => prepared,
        Err(crate::application::authoring::AuthoringPreparationFailure::OperatorMismatch {
            stage_id,
            actual_operator_id,
        }) => {
            return Err(ExtractColorTargetResponse::OperatorMismatch {
                stage_id,
                actual_operator_id,
            });
        }
        Err(error) => panic!("color preparation returned unrelated error: {error:?}"),
    };
    let frame = latest_frame
        .latest(channel_id)
        .ok_or(ExtractColorTargetResponse::NoFrame)?;
    Ok((
        AuthoringContext {
            channel_id: channel_id.clone(),
            mode_session_id: edit.mode_session_id,
            draft_version: edit.draft_version,
            frame,
        },
        prepared,
    ))
}

#[allow(clippy::result_large_err)]
fn prepare_shape_request(
    authoring: &dyn AuthoringService,
    edit: &EditMode,
    source: &ShapeExtractionSource,
    latest_frame: &crate::frame_store::ChannelFrameReader,
) -> Result<
    (
        AuthoringContext,
        crate::application::authoring::PreparedShapeAuthoring,
    ),
    ExtractShapeTemplateResponse,
> {
    let channel_id = match source {
        ShapeExtractionSource::ExistingStage { stage_id, .. } => stage_channel(edit, stage_id)
            .ok_or_else(|| ExtractShapeTemplateResponse::StageNotFound(stage_id.clone()))?,
        ShapeExtractionSource::NewStage { channel_id, .. } => channel_id,
    };
    let prepared = match authoring.prepare_shape(&edit.draft_config, source) {
        Ok(prepared) => prepared,
        Err(crate::application::authoring::AuthoringPreparationFailure::OperatorMismatch {
            stage_id,
            actual_operator_id,
        }) => {
            return Err(ExtractShapeTemplateResponse::OperatorMismatch {
                stage_id,
                actual_operator_id,
            });
        }
        Err(crate::application::authoring::AuthoringPreparationFailure::InvalidRoi) => {
            return Err(ExtractShapeTemplateResponse::InvalidRoi);
        }
        Err(crate::application::authoring::AuthoringPreparationFailure::InvalidThresholds) => {
            return Err(ExtractShapeTemplateResponse::InvalidThresholds);
        }
    };
    let frame = latest_frame
        .latest(channel_id)
        .ok_or(ExtractShapeTemplateResponse::NoFrame)?;
    Ok((
        AuthoringContext {
            channel_id: channel_id.clone(),
            mode_session_id: edit.mode_session_id,
            draft_version: edit.draft_version,
            frame,
        },
        prepared,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_driver(
    camera: CameraSessionDependencies,
    scheme_manager: SchemeManager,
    mut store: ChannelFrameStore,
    inspection: Arc<dyn InspectionCommands>,
    authoring: Arc<dyn AuthoringService>,
    presentation_registry: Arc<crate::application::presentation::OperatorPresentationRegistry>,
    mut commands: mpsc::Receiver<Command>,
    mut inspection_projection: watch::Receiver<InspectionActorProjection>,
    mut inspection_events: mpsc::UnboundedReceiver<InspectionEvent>,
    snapshots: watch::Sender<AppViewSnapshot>,
    startup: oneshot::Sender<()>,
    shutdown: Option<AppControllerShutdownDependencies>,
) {
    let mut shutdown = shutdown;
    let mut sessions = Sessions::default();
    let mut timings = Timings::default();
    let latest_frame = store.reader();

    // Home and Running become valid together; no AppState exists before this boundary.
    let lifecycle = ApplicationLifecycle::Running;
    let mut app_state = AppState::Home(Home);
    let (status, mut camera_projection) = watch::channel(CameraProjection::default());
    let mut command_status = CommandStatus::Idle;
    publish(
        &snapshots,
        &presentation_registry,
        lifecycle,
        &app_state,
        camera_projection.borrow_and_update().clone(),
        &inspection_projection.borrow_and_update(),
        command_status,
    );
    startup
        .send(())
        .expect("application startup requester dropped confirmation");
    info!("application running");

    let command_sequences = CommandSeqGenerator::new();
    let mode_sessions = ModeSessionIdGenerator::new();
    let pairing_ids = crate::domain::id::PairingIdGenerator::new();
    let mut pending_command: Option<PendingCommand> = None;
    let mut scheme_task: Option<JoinHandle<InternalMessage>> = None;
    let mut authoring_candidate = crate::application::editing::CandidateStore::default();
    loop {
        tokio::select! {
            () = sessions.event(&mut store, &status) => {
                if let Some(PendingCommand::RemoveChannel { change, .. }) = &pending_command
                    && let Some(id) = &change.removed
                    && !sessions.retiring(id,&status) {
                    status.send_modify(|map| { map.channels.remove(id); });
                    let Some(PendingCommand::RemoveChannel { change, respond, .. }) = pending_command.take() else { unreachable!() };
                    let response = change.commit(&mut app_state, &mut authoring_candidate);
                    finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                    respond.send(response).expect("draft requester dropped response");
                    continue;
                }
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, camera_projection.borrow_and_update().clone(), &inspection_projection.borrow(), command_status);
            }
            command = commands.recv(), if pending_command.is_none() => {
                let started = std::time::Instant::now();
                let command = command.expect("app controller command mailbox closed unexpectedly");
                if let Command::Shutdown(respond) = command {
                    let dependencies = shutdown.take().expect("app controller has no formal shutdown ownership");
                    run_shutdown(
                        sessions, store, status, timings,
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
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, camera_projection.borrow().clone(), &inspection_projection.borrow(), command_status);
                tokio::task::yield_now().await;
                let pairing_mode = |command| InvalidMode { command, actual:app_state.mode(),expected:&[AppMode::Home,AppMode::EditMode] };
                let enumerate = || {
                    let factory = Arc::clone(&camera.factory);
                    tokio::task::spawn_blocking(move || InternalMessage::CameraDevicesEnumerated {command_seq,result:factory.enumerate()})
                };
                match command {
                    Command::BeginPairing {source,respond} => {
                        let response = if app_state.mode() == AppMode::ProductionMode {
                            BeginPairingResponse::InvalidMode(pairing_mode(AppCommandKind::BeginPairing))
                        } else if let Err(error) = sessions.check_begin(&source,&app_state) {
                            BeginPairingResponse::PairingInvalid(error)
                        } else {
                            pending_command = Some(PendingCommand::BeginPairing {command_seq,source,respond});
                            scheme_task = Some(enumerate());
                            continue;
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("BeginPairing requester dropped response");
                    }
                    Command::StartDevicePreview {pairing_id,device_id,respond} => {
                        let response = if app_state.mode() == AppMode::ProductionMode {
                            StartDevicePreviewResponse::InvalidMode(pairing_mode(AppCommandKind::StartDevicePreview))
                        } else if let Err(error) = sessions.check_pairing(pairing_id,&app_state,Some(&device_id)) {
                            StartDevicePreviewResponse::PairingInvalid(error)
                        } else {
                            sessions.reap_interrupted(&mut store,&status);
                            if let Some(id) = sessions.preview(&device_id,None,&mut store,&status) {
                                StartDevicePreviewResponse::PreviewStarted(id)
                            } else {
                                let camera = camera.clone();
                                let mut stops = sessions.stops();
                                stops.retain(|device,_| device == &device_id);
                                pending_command = Some(PendingCommand::StartDevicePreview {command_seq,device_id:device_id.clone(),respond});
                                scheme_task = Some(tokio::spawn(async move {
                                    sessions::wait_stops(stops).await;
                                    InternalMessage::PreviewOpened { command_seq,result:sessions::open_device(&camera,&device_id).await }
                                }));
                                continue;
                            }
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("StartDevicePreview requester dropped response");
                    }
                    Command::StopDevicePreview {pairing_id,device_id,respond} => {
                        let response = if app_state.mode() == AppMode::ProductionMode {
                            StopDevicePreviewResponse::InvalidMode(pairing_mode(AppCommandKind::StopDevicePreview))
                        } else if let Err(error) = sessions.check_pairing(pairing_id,&app_state,Some(&device_id)) {
                            StopDevicePreviewResponse::PairingInvalid(error)
                        } else {
                            sessions.reap_interrupted(&mut store,&status);
                            let stops = sessions.stop_previews(Some(&device_id),&mut store,&status);
                            pending_command = Some(PendingCommand::StopDevicePreview {command_seq,respond});
                            scheme_task = Some(wait_previews(command_seq,stops));
                            continue;
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("StopDevicePreview requester dropped response");
                    }
                    Command::CancelPairing {pairing_id,respond} => {
                        let response = if app_state.mode() == AppMode::ProductionMode {
                            CancelPairingResponse::InvalidMode(pairing_mode(AppCommandKind::CancelPairing))
                        } else if let Err(error) = sessions.check_pairing(pairing_id,&app_state,None) {
                            CancelPairingResponse::PairingInvalid(error)
                        } else {
                            sessions.reap_interrupted(&mut store,&status);
                            let stops = sessions.stop_previews(None,&mut store,&status);
                            pending_command = Some(PendingCommand::CancelPairing {command_seq,respond});
                            scheme_task = Some(wait_previews(command_seq,stops));
                            continue;
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("CancelPairing requester dropped response");
                    }
                    Command::ConfirmColorForInsert { request, respond } => {
                        let response = super::editing::confirm_color_for_insert(&app_state, &request, &mut authoring_candidate);
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ConfirmColorForInsert requester dropped response");
                    }
                    Command::ModifyDraft { expected_draft_version, input, respond } => {
                        let change = super::editing::prepare_change(&app_state, expected_draft_version, input, &authoring_candidate, &presentation_registry, &scheme_manager);
                        let response = match change {
                            Ok(change) => {
                                if let Some(id) = &change.removed {
                                    sessions.remove_channel(id, &mut store, &status);
                                    if sessions.retiring(id,&status) {
                                        pending_command = Some(PendingCommand::RemoveChannel { command_seq, respond, change });
                                        continue;
                                    }
                                    status.send_modify(|map| { map.channels.remove(id); });
                                }
                                change.commit(&mut app_state, &mut authoring_candidate)
                            }
                            Err(error) => error,
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("draft requester dropped response");
                    }
                    Command::CancelAuthoring { request, respond } => {
                        let cancelled = authoring_candidate.cancel(request.token());
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(cancelled).expect("CancelAuthoring requester dropped response");
                    }
                    Command::ListSchemeChannels { path, respond } => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(ListSchemeChannelsResponse::InvalidMode(invalid_mode(AppCommandKind::ListSchemeChannels, app_state.mode(), AppMode::Home))).expect("ListSchemeChannels requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::ListSchemeChannels { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::ChannelsListed { command_seq, result: manager.list_scheme_channels(path).await }
                            }));
                        }
                    }
                    Command::OpenEditChannels { bindings, respond } => {
                        if let AppState::EditMode(edit) = &app_state {
                            if sessions.pairing_active() {
                                finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                                respond.send(OpenEditChannelsResponse::PairingInvalid(PairingInvalid::AlreadyActive)).expect("OpenEditChannels requester dropped response");
                                continue;
                            }
                            let ids: Vec<_> = edit.draft_config.channels.iter().map(|c| c.channel_id.clone()).collect();
                            let active = sessions.bindings(&mut store, &status);
                            match validate_bindings(&ids, &bindings, BindingScope::Edit { active: &active }) {
                                Ok(selected) => {
                                    let channel_ids = ids.into_iter().filter(|id| bindings.iter().any(|b| &b.channel_id == id)).collect();
                                    pending_command = Some(PendingCommand::OpenEditChannels { command_seq, respond, channel_ids });
                                    let camera = camera.clone();
                                    let stops = sessions.stops();
                                    scheme_task = Some(tokio::spawn(async move {
                                        InternalMessage::EditOpened { command_seq, result: OpenBatch::open(camera, selected.to_open, selected.reused, stops).await }
                                    }));
                                }
                                Err(error) => {
                                    finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                                    respond.send(OpenEditChannelsResponse::BindingInvalid(error)).expect("OpenEditChannels requester dropped response");
                                }
                            }
                        } else {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(OpenEditChannelsResponse::InvalidMode(invalid_mode(AppCommandKind::OpenEditChannels, app_state.mode(), AppMode::EditMode))).expect("OpenEditChannels requester dropped response");
                        }
                    }
                    Command::EnumerateCameraDevices(respond) => {
                        if app_state.mode() == AppMode::ProductionMode {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnumerateCameraDevicesResponse::InvalidMode(InvalidMode { command: AppCommandKind::EnumerateCameraDevices, actual: app_state.mode(), expected: &[AppMode::Home, AppMode::EditMode] })).expect("EnumerateCameraDevices requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::Enumerate { command_seq, respond });
                            scheme_task = Some(enumerate());
                        }
                    }
                    Command::EnterEditMode { path, respond } => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterEditModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterEditMode, app_state.mode(), AppMode::Home))).expect("EnterEditMode requester dropped response");
                        } else if sessions.pairing_active() {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterEditModeResponse::PairingInvalid(PairingInvalid::AlreadyActive)).expect("EnterEditMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterEdit { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::EditPrepared {
                                    command_seq,
                                    result: manager.load_for_edit(path).await,
                                }
                            }));
                        }
                    }
                    Command::EnterProductionMode { path, bindings, respond } => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterProductionModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterProductionMode, app_state.mode(), AppMode::Home))).expect("EnterProductionMode requester dropped response");
                        } else if sessions.pairing_active() {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterProductionModeResponse::PairingInvalid(PairingInvalid::AlreadyActive)).expect("EnterProductionMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterProduction { command_seq, respond });
                            let manager = scheme_manager.clone();
                            let camera = camera.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::ProductionPrepared {
                                    command_seq,
                                    result: prepare_production_mode(manager, camera, path, bindings).await,
                                }
                            }));
                        }
                    }
                    Command::ExtractColorTarget { expected_draft_version, source, respond } => {
                        authoring_candidate.clear();
                        let guarded = if lifecycle != ApplicationLifecycle::Running {
                            Err(ExtractColorTargetResponse::ShuttingDown)
                        } else if let AppState::EditMode(edit) = &app_state {
                            if expected_draft_version != edit.draft_version {
                                Err(ExtractColorTargetResponse::DraftVersionConflict { expected: expected_draft_version, actual: edit.draft_version })
                            } else {
                                prepare_color_request(&*authoring, edit, &source, &latest_frame)
                            }
                        } else {
                            Err(ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode)))
                        };
                        match guarded {
                            Err(response) => { finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(response).expect("ExtractColorTarget requester dropped response"); }
                            Ok((context, prepared)) => {
                                let existing_stage_id = prepared.existing_stage_id.clone();
                                let expected_operator_id = prepared.expected_operator_id.clone();
                                pending_command = Some(PendingCommand::ExtractColor { command_seq, respond, channel_id: context.channel_id.clone(), mode_session_id: context.mode_session_id, draft_version: context.draft_version, existing_stage_id, expected_operator_id });
                                let authoring = Arc::clone(&authoring);
                                scheme_task = Some(tokio::task::spawn_blocking(move || InternalMessage::ColorTargetExtracted { command_seq, result: authoring.extract_color(context, prepared) }));
                            }
                        }
                    }
                    Command::ExtractShapeTemplate { expected_draft_version, source, respond } => {
                        authoring_candidate.clear();
                        let guarded = if lifecycle != ApplicationLifecycle::Running {
                            Err(ExtractShapeTemplateResponse::ShuttingDown)
                        } else if let AppState::EditMode(edit) = &app_state {
                            if expected_draft_version != edit.draft_version {
                                Err(ExtractShapeTemplateResponse::DraftVersionConflict { expected: expected_draft_version, actual: edit.draft_version })
                            } else {
                                prepare_shape_request(&*authoring, edit, &source, &latest_frame)
                            }
                        } else {
                            Err(ExtractShapeTemplateResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractShapeTemplate, app_state.mode(), AppMode::EditMode)))
                        };
                        match guarded {
                            Err(response) => { finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(response).expect("ExtractShapeTemplate requester dropped response"); }
                            Ok((context, prepared)) => {
                                let source_stage_id = prepared.source_stage_id.clone();
                                let expected_operator_id = prepared.expected_operator_id.clone();
                                pending_command = Some(PendingCommand::ExtractShape { command_seq, respond, channel_id: context.channel_id.clone(), mode_session_id: context.mode_session_id, draft_version: context.draft_version, source_stage_id, expected_operator_id });
                                let authoring = Arc::clone(&authoring);
                                scheme_task = Some(tokio::task::spawn_blocking(move || InternalMessage::ShapeTemplateExtracted { command_seq, result: authoring.extract_shape(context, prepared) }));
                            }
                        }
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
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(ValidateDraftResponse::InvalidMode(invalid_mode(AppCommandKind::ValidateDraft, app_state.mode(), AppMode::EditMode))).expect("ValidateDraft requester dropped response");
                        }
                    }
                    Command::SaveDraft(respond) => {
                        if let AppState::EditMode(edit) = &app_state {
                            let config = edit.draft_config.clone();
                            let next_versions = save_versions(config.revision, edit.draft_version);
                            let path = edit.config_path.clone();
                            pending_command = Some(PendingCommand::Save { command_seq, respond });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::DraftSaved { command_seq, result: manager.save_draft(path, config, next_versions).await }
                            }));
                        } else {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(SaveDraftResponse::InvalidMode(invalid_mode(AppCommandKind::SaveDraft, app_state.mode(), AppMode::EditMode))).expect("SaveDraft requester dropped response");
                        }
                    }
                    Command::StartTestInspection(scope, respond) => {
                        let timer = RequestTimer::test(started, scope.clone());
                        if let AppState::EditMode(edit) = &app_state {
                            let mode_session_id = edit.mode_session_id;
                            let config = edit.draft_config.clone();
                            let source = InspectionSource::capture(&config, &scope, Some(edit.draft_content_id));
                            pending_command = Some(PendingCommand::Test { source, command_seq, respond, mode_session_id, timer });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::TestPlanBuilt { command_seq, result: manager.build_test_plan(config, scope).await }
                            }));
                        } else {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            timer.reject(app_state.mode_session_id(), "InvalidMode");
                            respond.send(StartTestInspectionResponse::InvalidMode(invalid_mode(AppCommandKind::StartTestInspection, app_state.mode(), AppMode::EditMode))).expect("StartTestInspection requester dropped response");
                        }
                    }
                    Command::StartProductionInspection(respond) => {
                        let result = if let AppState::ProductionMode(production) = &mut app_state {
                            let mode_session_id = production.mode_session_id;
                            let plan = InspectionTaskPlan::Workpiece(Arc::clone(&production.production_plan));
                            match prepare_inspection(&sessions, &status, mode_session_id, InspectionKind::Production, plan) {
                                Err(PinError::Unavailable(error)) => StartProductionInspectionResponse::CameraUnavailable(error),
                                Err(PinError::NoFrame(id)) => StartProductionInspectionResponse::NoFrame(id),
                                Ok(request) => match inspection.submit(request).await {
                                    SubmitInspectionResponse::Accepted(metadata) => {
                                        let source = InspectionSource::capture(&production.loaded_config, &InspectionScope::Workpiece, None);
                                        production.feedback.accept(&metadata, source);
                                        StartProductionInspectionResponse::InspectionAccepted(metadata)
                                    },
                                    SubmitInspectionResponse::Busy(metadata) => StartProductionInspectionResponse::Busy(metadata),
                                }
                            }
                        } else {
                            StartProductionInspectionResponse::InvalidMode(invalid_mode(AppCommandKind::StartProductionInspection, app_state.mode(), AppMode::ProductionMode))
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        timings.production_response(started, app_state.mode_session_id(), &result);
                        respond.send(result).expect("StartProductionInspection requester dropped response");
                    }
                    Command::ReturnHome(respond) => {
                        authoring_candidate.clear();
                        let mode_session_id = app_state.mode_session_id();
                        if mode_session_id.is_some() || sessions.pairing_active() || sessions.has_stops() {
                            sessions.end_pairing(&mut store,&status);
                            let mut closing = std::mem::take(&mut sessions);
                            let status = status.clone();
                            pending_command = Some(PendingCommand::ReturnHome {
                                command_seq,
                                respond,
                                mode_session_id,
                            });
                            scheme_task = Some(tokio::spawn(async move {
                                closing.stop_all(status).await;
                                closing.finish().await;
                                InternalMessage::CameraSessionStopped { command_seq }
                            }));
                        } else {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                        }
                    }
                    Command::Shutdown(_) => unreachable!("Shutdown is handled before foreground sequencing"),
                }
            }
            completion = async { scheme_task.as_mut().expect("guarded Scheme Manager task missing").await }, if scheme_task.is_some() => {
                let message = background_completion(completion);
                scheme_task.take();
                let pending = pending_command.take().expect("Scheme Manager completion without current command");
                assert_eq!(pending.command_seq(), internal_command_seq(&message), "Scheme Manager completion generation mismatch");
                match (pending, message) {
                    (PendingCommand::BeginPairing {source,respond,..}, InternalMessage::CameraDevicesEnumerated {result,..}) => {
                        let response = match result {
                            Ok(devices) => {
                                let pairing_id = pairing_ids.next();
                                sessions.begin(pairing_id,source,&devices,&status);
                                BeginPairingResponse::PairingStarted {pairing_id,devices}
                            }
                            Err(error) => BeginPairingResponse::EnumerationFailed(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("BeginPairing requester dropped response");
                    }
                    (PendingCommand::StartDevicePreview {device_id,respond,..},InternalMessage::PreviewOpened {result,..}) => {
                        let response = match result {
                            Ok(session) => {
                                let id = sessions.preview(&device_id,Some(session),&mut store,&status).unwrap();
                                sessions.reap_interrupted(&mut store,&status);
                                StartDevicePreviewResponse::PreviewStarted(id)
                            }
                            Err(reason) => StartDevicePreviewResponse::PreviewUnavailable {device_id,reason},
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("StartDevicePreview requester dropped response");
                    }
                    (PendingCommand::StopDevicePreview {respond,..},InternalMessage::PreviewsStopped {..}) => {
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(StopDevicePreviewResponse::PreviewStopped).expect("StopDevicePreview requester dropped response");
                    }
                    (PendingCommand::CancelPairing {respond,..},InternalMessage::PreviewsStopped {..}) => {
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(CancelPairingResponse::PairingCancelled).expect("CancelPairing requester dropped response");
                    }
                    (PendingCommand::Enumerate { respond, .. }, InternalMessage::CameraDevicesEnumerated { result, .. }) => {
                        let response = match result {
                            Ok(devices) => EnumerateCameraDevicesResponse::Devices(devices),
                            Err(error) => EnumerateCameraDevicesResponse::EnumerationFailed(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnumerateCameraDevices requester dropped response");
                    }
                    (PendingCommand::ListSchemeChannels { respond, .. }, InternalMessage::ChannelsListed { result, .. }) => {
                        let response = match result {
                            Ok(channels) => ListSchemeChannelsResponse::SchemeChannels(channels),
                            Err(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic }) => ListSchemeChannelsResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ListSchemeChannelsResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("channel query returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ListSchemeChannels requester dropped response");
                    }
                    (PendingCommand::EnterEdit { respond, .. }, InternalMessage::EditPrepared { result, .. }) => {
                        let response = match result {
                            Ok(loaded) => {
                                let id = mode_sessions.next();
                                app_state = AppState::EditMode(EditMode { mode_session_id: id, config_path: loaded.config_path, draft_config: loaded.config, draft_version: 0, draft_content_id: Default::default(), feedback: Default::default() });
                                EnterEditModeResponse::EnteredEditMode(id)
                            }
                            Err(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic }) => EnterEditModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => EnterEditModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("edit load returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterEditMode requester dropped response");
                    }
                    (PendingCommand::OpenEditChannels { respond, command_seq, channel_ids }, InternalMessage::EditOpened { result, .. }) => {
                        let response = match result {
                            Ok(batch) => {
                                if let Some(error) = sessions.interrupted(&batch) {
                                    pending_command = Some(PendingCommand::OpenEditChannels { command_seq, respond, channel_ids });
                                    scheme_task = Some(tokio::spawn(async move {
                                        batch.rollback().await;
                                        InternalMessage::EditOpened { command_seq, result: Err(error) }
                                    }));
                                    continue;
                                }
                                sessions.commit(batch, &mut store, &status);
                                OpenEditChannelsResponse::ChannelsOpened(channel_ids)
                            }
                            Err(error) => OpenEditChannelsResponse::CameraUnavailable(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("OpenEditChannels requester dropped response");
                    }
                    (PendingCommand::EnterProduction { respond, command_seq }, InternalMessage::ProductionPrepared { result, .. }) => {
                        let response = match result {
                            Ok((loaded, batch)) => {
                                if let Some(error) = sessions.interrupted(&batch) {
                                    pending_command = Some(PendingCommand::EnterProduction { command_seq, respond });
                                    scheme_task = Some(tokio::spawn(async move {
                                        batch.rollback().await;
                                        InternalMessage::ProductionPrepared { command_seq, result: Err(ModePreparationError::Camera(error)) }
                                    }));
                                    continue;
                                }
                                let id = mode_sessions.next();
                                app_state = AppState::ProductionMode(ProductionMode { mode_session_id: id, config_path: loaded.config_path, loaded_config: loaded.config, production_plan: loaded.plan, feedback: Default::default() });
                                sessions.commit(batch, &mut store, &status);
                                EnterProductionModeResponse::EnteredProductionMode(id)
                            }
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic })) => EnterProductionModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigInvalid { location, code, diagnostic })) => EnterProductionModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(ModePreparationError::Scheme(error)) => panic!("production load returned unrelated error: {error:?}"),
                            Err(ModePreparationError::Binding(error)) => EnterProductionModeResponse::BindingInvalid(error),
                            Err(ModePreparationError::Camera(error)) => EnterProductionModeResponse::CameraUnavailable(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterProductionMode requester dropped response");
                    }
                    (PendingCommand::Validate { respond, .. }, InternalMessage::DraftValidated { result, .. }) => {
                        let response = match result { Ok(()) => ValidateDraftResponse::DraftValid, Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ValidateDraftResponse::ConfigInvalid { location, code, diagnostic }, Err(error) => panic!("validation returned unrelated error: {error:?}") };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ValidateDraft requester dropped response");
                    }
                    (PendingCommand::Save { respond, .. }, InternalMessage::DraftSaved { result, .. }) => {
                        let response = match result {
                            Ok((saved_config, draft_version)) => {
                                let AppState::EditMode(edit) = &mut app_state else { panic!("save completion outside EditMode") };
                                authoring_candidate.clear();
                                edit.draft_config = saved_config;
                                edit.draft_version = draft_version;
                                SaveDraftResponse::DraftSaved {
                                    scheme_id: edit.draft_config.scheme_id.clone(),
                                    revision: edit.draft_config.revision,
                                    draft_version,
                                }
                            }
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => SaveDraftResponse::ConfigInvalid { location, code, diagnostic },
                            Err(AppCommandError::ConfigSaveFailed { config_path, phase, diagnostic }) => SaveDraftResponse::ConfigSaveFailed { config_path, phase, diagnostic },
                            Err(error) => panic!("save returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("SaveDraft requester dropped response");
                    }
                    (PendingCommand::Test { source, respond, mode_session_id, timer, .. }, InternalMessage::TestPlanBuilt { result, .. }) => {
                        let response = match result {
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => StartTestInspectionResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("test plan returned unrelated error: {error:?}"),
                            Ok(plan) => match prepare_inspection(&sessions, &status, mode_session_id, InspectionKind::Test, plan) {
                                Err(PinError::Unavailable(error)) => StartTestInspectionResponse::CameraUnavailable(error),
                                Err(PinError::NoFrame(id)) => StartTestInspectionResponse::NoFrame(id),
                                Ok(request) => match inspection.submit(request).await {
                                    SubmitInspectionResponse::Accepted(metadata) => {
                                        let AppState::EditMode(edit) = &mut app_state else { unreachable!() };
                                        edit.feedback.accept(&metadata, source);
                                        StartTestInspectionResponse::InspectionAccepted(metadata)
                                    },
                                    SubmitInspectionResponse::Busy(metadata) => StartTestInspectionResponse::Busy(metadata),
                                }
                            },
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        timings.test_response(timer, mode_session_id, &response);
                        respond.send(response).expect("StartTestInspection requester dropped response");
                    }
                    (PendingCommand::ExtractColor { respond, channel_id, mode_session_id, draft_version, existing_stage_id, expected_operator_id, .. }, InternalMessage::ColorTargetExtracted { result, .. }) => {
                        let response = if lifecycle != ApplicationLifecycle::Running {
                            ExtractColorTargetResponse::ShuttingDown
                        } else if let AppState::EditMode(edit) = &app_state {
                            if edit.mode_session_id != mode_session_id {
                                ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                            } else if edit.draft_version != draft_version {
                                ExtractColorTargetResponse::DraftVersionConflict { expected: draft_version, actual: edit.draft_version }
                            } else if let Some(stage_id) = existing_stage_id.as_ref() {
                                match edit.draft_config.channels.iter().filter(|c| c.channel_id == channel_id).flat_map(|c| &c.stages).find(|stage| stage.stage_id == *stage_id) {
                                    None => ExtractColorTargetResponse::StageNotFound(stage_id.clone()),
                                    Some(stage) if stage.operator_id != expected_operator_id => ExtractColorTargetResponse::OperatorMismatch { stage_id: stage_id.clone(), actual_operator_id: stage.operator_id.clone() },
                                    Some(_) => match result { Ok(candidate) => ExtractColorTargetResponse::Candidate(candidate), Err(error) => ExtractColorTargetResponse::ExtractionFailed(error) },
                                }
                            } else { match result { Ok(candidate) => ExtractColorTargetResponse::Candidate(candidate), Err(error) => ExtractColorTargetResponse::ExtractionFailed(error) } }
                        } else {
                            ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                        };
                        if let ExtractColorTargetResponse::Candidate(candidate) = &response { assert_eq!(candidate.channel_id(), &channel_id); authoring_candidate.register(candidate.token(), existing_stage_id.is_none()); }
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractColorTarget requester dropped response");
                    }
                    (PendingCommand::ExtractShape { respond, channel_id, mode_session_id, draft_version, source_stage_id, expected_operator_id, .. }, InternalMessage::ShapeTemplateExtracted { result, .. }) => {
                        let response = driver_responses::shape_completion_response(
                            lifecycle, &app_state, mode_session_id, draft_version, &channel_id,
                            source_stage_id.as_ref(), &expected_operator_id, || match result {
                                Ok(candidate) => ExtractShapeTemplateResponse::Candidate(candidate),
                                Err(error) => shape_failure_response(error),
                            });
                        if let ExtractShapeTemplateResponse::Candidate(candidate) = &response { assert_eq!(candidate.channel_id(), &channel_id); authoring_candidate.register(candidate.token(), false); }
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractShapeTemplate requester dropped response");
                    }
                    (PendingCommand::ReturnHome { respond, mode_session_id, .. }, InternalMessage::CameraSessionStopped { .. }) => {
                        store.commit(Default::default());
                        app_state = AppState::Home(Home);
                        status.send_replace(CameraProjection::default());
                        publish(
                            &snapshots,
                            &presentation_registry,
                            lifecycle,
                            &app_state,
                            camera_projection.borrow_and_update().clone(),
                            &inspection_projection.borrow(),
                            command_status,
                        );
                        std::mem::take(&mut timings).cancel("ReturnHome");
                        if let Some(mode_session_id) = mode_session_id { inspection.cancel_for_session(CancelInspectionForSession { mode_session_id }); }
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                    }
                    _ => panic!("background completion type mismatch"),
                }
            }
            changed = camera_projection.changed() => {
                changed.expect("camera status sender dropped");
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, camera_projection.borrow_and_update().clone(), &inspection_projection.borrow(), command_status);
            }
            changed = inspection_projection.changed() => {
                changed.expect("inspection projection sender closed unexpectedly");
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, camera_projection.borrow().clone(), &inspection_projection.borrow_and_update(), command_status);
            }
            event = inspection_events.recv() => {
                let event = event.expect("inspection event channel closed unexpectedly");
                if lifecycle != ApplicationLifecycle::Running { continue; }
                // An older task can finish after its display slot has been superseded.
                let (metadata, outcome) = match &event {
                    InspectionEvent::InspectionCompleted { presentation } => (presentation.metadata(), "success"),
                    InspectionEvent::InspectionFailed { presentation } => (presentation.metadata(), "failed"),
                    InspectionEvent::InspectionTimedOut { metadata } => (metadata, "timeout"),
                };
                timings.finish(metadata.mode_session_id(), metadata.inspection_id(), outcome);
                let update = match &mut app_state {
                    AppState::EditMode(edit) => edit.feedback.observe(edit.mode_session_id, event),
                    AppState::ProductionMode(production) => production.feedback.observe(production.mode_session_id, event),
                    AppState::Home(_) => false,
                };
                if update {
                    publish(&snapshots, &presentation_registry, lifecycle, &app_state, camera_projection.borrow().clone(), &inspection_projection.borrow(), command_status);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::authoring::ShapeExtractionFailure as F;

    #[tokio::test]
    async fn validation_precedes_version_overflow_and_overflow_never_writes() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let original = super::super::tests::VALID_EMPTY;
        std::fs::write(file.path(), original).unwrap();
        let manager = SchemeManager::from_registry(Arc::new(
            crate::scheme::OperatorRegistry::formal(std::time::Duration::MAX),
        ));
        let mut config = crate::scheme::decode(original).unwrap();
        config.name.clear();
        config.revision = u64::MAX;
        assert!(matches!(
            manager
                .save_draft(
                    file.path().into(),
                    config.clone(),
                    save_versions(config.revision, u64::MAX)
                )
                .await,
            Err(AppCommandError::ConfigInvalid { .. })
        ));
        config.name = "Valid".into();
        for (revision, version) in [(u64::MAX, 1), (1, u64::MAX)] {
            let mut draft = config.clone();
            draft.revision = revision;
            let path = file.path().to_owned();
            let manager = manager.clone();
            let task = tokio::spawn(async move {
                manager
                    .save_draft(path, draft, save_versions(revision, version))
                    .await
            });
            assert!(task.await.unwrap_err().is_panic());
            assert_eq!(std::fs::read(file.path()).unwrap(), original);
        }
    }

    #[test]
    fn interruption_during_next_read_keeps_the_already_pinned_frame() {
        use crate::frame_store::latest_frame_store_with_shutdown;
        let (first_writer, first, stop) = latest_frame_store_with_shutdown();
        let (second_writer, second, _) = latest_frame_store_with_shutdown();
        let first_frame = super::super::tests::frame(1);
        first_writer.publish(first_frame.clone());
        second_writer.publish(super::super::tests::frame(2));
        let right = ChannelId::new("right").unwrap();
        let left = ChannelId::new("left").unwrap();
        let frames = pin_frames([&right, &left].into_iter(), |id| {
            if id == &right {
                Ok(&first)
            } else {
                stop.interrupt();
                Ok(&second)
            }
        })
        .unwrap();
        assert!(Arc::ptr_eq(frames.get(&right).unwrap(), &first_frame));
        assert!(matches!(pin_frames([&right].into_iter(), |_| Ok(&first)),
            Err(PinError::Unavailable(CameraUnavailable { channel_id, reason: CameraUnavailableReason::CaptureInterrupted })) if channel_id == right));
    }

    #[test]
    fn neutral_shape_failures_preserve_response_classification() {
        let cases = [
            (F::InvalidRoiEdge, ExtractShapeTemplateResponse::InvalidRoi),
            (
                F::RoiEdgeOutOfBounds,
                ExtractShapeTemplateResponse::InvalidRoi,
            ),
            (
                F::EmptyRasterizedRoi,
                ExtractShapeTemplateResponse::InvalidRoi,
            ),
            (
                F::InvalidThresholds,
                ExtractShapeTemplateResponse::InvalidThresholds,
            ),
            (F::NoEdges, ExtractShapeTemplateResponse::NoEdges),
            (F::TooFewEdges, ExtractShapeTemplateResponse::TooFewEdges),
            (
                F::TemplateTooFewEdgePoints,
                ExtractShapeTemplateResponse::TooFewEdges,
            ),
            (F::TooManyEdges, ExtractShapeTemplateResponse::TooManyEdges),
            (
                F::DimensionsExceeded,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::ArithmeticOverflow,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::CoordinateOutOfBounds,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplateInvalidWidth,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplateInvalidHeight,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplatePixelCountExceeded,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplateTooManyEdgePoints,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplatePointOutOfBounds,
                ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ),
            (
                F::TemplatePointsNotStrictlyOrdered,
                ExtractShapeTemplateResponse::ExtractionFailed,
            ),
            (
                F::TemplateIntegrityMismatch,
                ExtractShapeTemplateResponse::ExtractionFailed,
            ),
        ];
        for (failure, expected) in cases {
            assert_eq!(shape_failure_response(failure), expected);
        }
    }
}
