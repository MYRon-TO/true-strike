//! Application driver: the serialized foreground-command loop and shutdown path.

use super::*;

use super::super::message::AppCommandKind;
use super::super::state::{EditMode, Home, ProductionMode};
use super::shutdown::run_shutdown;
use crate::camera::message::OpenCameraResponse;
use crate::domain::id::CommandSeqGenerator;
use tracing::info;

#[path = "driver_responses.rs"]
mod driver_responses;

pub(super) use driver_responses::background_completion;
use driver_responses::increment_version;
#[cfg(test)]
#[allow(unused_imports)]
pub(super) use driver_responses::{shape_completion_response, shape_response};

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

#[allow(clippy::result_large_err)]
fn prepare_shape_request(
    authoring: &dyn AuthoringService,
    edit: &EditMode,
    source: &ShapeExtractionSource,
    latest_frame: &LatestFrameReader,
) -> Result<
    (
        crate::domain::id::ModeSessionId,
        u64,
        crate::application::authoring::PreparedShapeAuthoring,
        Arc<crate::domain::frame::Frame>,
    ),
    ExtractShapeTemplateResponse,
> {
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
    latest_frame
        .latest()
        .map(|frame| (edit.mode_session_id, edit.draft_version, prepared, frame))
        .ok_or(ExtractShapeTemplateResponse::NoFrame)
}

async fn open_camera_session(
    camera: CameraSessionDependencies,
    device_id: String,
) -> Result<ActiveCameraSession, ModePreparationError> {
    camera.store.clear();
    let session = camera.spawn();
    match session.client.open(device_id).await {
        OpenCameraResponse::CameraCapturing => Ok(session),
        OpenCameraResponse::CameraOpenFailed(error) => {
            session
                .completion
                .await
                .expect("failed camera actor panicked or was cancelled");
            camera.store.clear();
            Err(ModePreparationError::Camera(error))
        }
    }
}

async fn prepare_edit_mode(
    manager: SchemeManager,
    camera: CameraSessionDependencies,
    path: PathBuf,
    device_id: String,
) -> Result<PreparedEditMode, ModePreparationError> {
    let loaded = manager
        .load_for_edit(path)
        .await
        .map_err(ModePreparationError::Scheme)?;
    let camera = open_camera_session(camera, device_id).await?;
    Ok(PreparedEditMode { loaded, camera })
}

async fn prepare_production_mode(
    manager: SchemeManager,
    camera: CameraSessionDependencies,
    path: PathBuf,
    device_id: String,
) -> Result<PreparedProductionMode, ModePreparationError> {
    let loaded = manager
        .load_for_production(path)
        .await
        .map_err(ModePreparationError::Scheme)?;
    let camera = open_camera_session(camera, device_id).await?;
    Ok(PreparedProductionMode { loaded, camera })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_driver(
    camera: CameraSessionDependencies,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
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
    let mut active_camera_session: Option<ActiveCameraSession> = None;

    // Home and Running become valid together; no AppState exists before this boundary.
    let lifecycle = ApplicationLifecycle::Running;
    let mut app_state = AppState::Home(Home);
    let (inactive_camera_projection, mut camera_projection) =
        watch::channel(CameraActorProjection::NotStarted);
    let mut camera_projection_open = true;
    let mut command_status = CommandStatus::Idle;
    publish(
        &snapshots,
        &presentation_registry,
        lifecycle,
        &app_state,
        *camera_projection.borrow_and_update(),
        &inspection_projection.borrow_and_update(),
        command_status,
    );
    startup
        .send(())
        .expect("application startup requester dropped confirmation");
    info!("application running");

    let command_sequences = CommandSeqGenerator::new();
    let mode_sessions = ModeSessionIdGenerator::new();
    let mut pending_command: Option<PendingCommand> = None;
    let mut scheme_task: Option<JoinHandle<InternalMessage>> = None;
    let mut authoring_candidate = crate::application::editing::CandidateStore::default();
    loop {
        tokio::select! {
            command = commands.recv(), if pending_command.is_none() => {
                let command = command.expect("app controller command mailbox closed unexpectedly");
                if let Command::Shutdown(respond) = command {
                    let dependencies = shutdown.take().expect("app controller has no formal shutdown ownership");
                    run_shutdown(
                        active_camera_session.take(),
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
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                tokio::task::yield_now().await;
                match command {
                    Command::ConfirmColorForInsert { request, respond } => {
                        let response = super::editing::confirm_color_for_insert(&app_state, &request, &mut authoring_candidate);
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ConfirmColorForInsert requester dropped response");
                    }
                    Command::EditDraft { expected_draft_version, request, respond } => {
                        let response = super::editing::edit_draft(&mut app_state, expected_draft_version, &request, &mut authoring_candidate, &presentation_registry, &scheme_manager);
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EditDraft requester dropped response");
                    }
                    Command::CancelAuthoring { request, respond } => {
                        let cancelled = authoring_candidate.cancel(request.token());
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(cancelled).expect("CancelAuthoring requester dropped response");
                    }
                    Command::EnumerateCameraDevices(respond) => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnumerateCameraDevicesResponse::InvalidMode(invalid_mode(AppCommandKind::EnumerateCameraDevices, app_state.mode(), AppMode::Home))).expect("EnumerateCameraDevices requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::Enumerate { command_seq, respond });
                            let factory = Arc::clone(&camera.factory);
                            scheme_task = Some(tokio::task::spawn_blocking(move || {
                                InternalMessage::CameraDevicesEnumerated { command_seq, result: factory.enumerate() }
                            }));
                        }
                    }
                    Command::EnterEditMode { path, camera_device_id, respond } => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterEditModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterEditMode, app_state.mode(), AppMode::Home))).expect("EnterEditMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterEdit { command_seq, respond });
                            let manager = scheme_manager.clone();
                            let camera = camera.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::EditPrepared {
                                    command_seq,
                                    result: prepare_edit_mode(manager, camera, path, camera_device_id).await,
                                }
                            }));
                        }
                    }
                    Command::EnterProductionMode { path, camera_device_id, respond } => {
                        if app_state.mode() != AppMode::Home {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                            respond.send(EnterProductionModeResponse::InvalidMode(invalid_mode(AppCommandKind::EnterProductionMode, app_state.mode(), AppMode::Home))).expect("EnterProductionMode requester dropped response");
                        } else {
                            pending_command = Some(PendingCommand::EnterProduction { command_seq, respond });
                            let manager = scheme_manager.clone();
                            let camera = camera.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::ProductionPrepared {
                                    command_seq,
                                    result: prepare_production_mode(manager, camera, path, camera_device_id).await,
                                }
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
                                        let version = increment_version(edit.draft_version, "draft_version exhausted");
                                        edit.draft_config = candidate;
                                        edit.draft_version = version;
                                        authoring_candidate.clear();
                                        ModifyDraftResponse::DraftModified(version)
                                    }
                                    Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ModifyDraftResponse::ConfigInvalid { location, code, diagnostic },
                                    Err(error) => panic!("mutation returned unrelated error: {error:?}"),
                                }
                            }
                        } else {
                            ModifyDraftResponse::InvalidMode(invalid_mode(AppCommandKind::ModifyDraft, app_state.mode(), AppMode::EditMode))
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ModifyDraft requester dropped response");
                    }
                    Command::ExtractColorTarget { expected_draft_version, source, respond } => {
                        authoring_candidate.clear();
                        let guarded = if lifecycle != ApplicationLifecycle::Running {
                            Err(ExtractColorTargetResponse::ShuttingDown)
                        } else if let AppState::EditMode(edit) = &app_state {
                            if expected_draft_version != edit.draft_version {
                                Err(ExtractColorTargetResponse::DraftVersionConflict { expected: expected_draft_version, actual: edit.draft_version })
                            } else if let ColorExtractionSource::ExistingStage { stage_id } = &source {
                                if !edit.draft_config.stages.iter().any(|stage| stage.stage_id == *stage_id) {
                                    Err(ExtractColorTargetResponse::StageNotFound(stage_id.clone()))
                                } else {
                                    match authoring.prepare_color(&edit.draft_config, &source) {
                                        Err(crate::application::authoring::AuthoringPreparationFailure::OperatorMismatch { stage_id, actual_operator_id }) => Err(ExtractColorTargetResponse::OperatorMismatch { stage_id, actual_operator_id }),
                                        Err(error) => panic!("color preparation returned unrelated error: {error:?}"),
                                        Ok(prepared) => match latest_frame.latest() {
                                            Some(frame) => Ok((edit.mode_session_id, edit.draft_version, prepared, frame)),
                                            None => Err(ExtractColorTargetResponse::NoFrame),
                                        },
                                    }
                                }
                            } else {
                                match authoring.prepare_color(&edit.draft_config, &source) {
                                    Err(error) => panic!("new-stage color preparation failed: {error:?}"),
                                    Ok(prepared) => match latest_frame.latest() {
                                        Some(frame) => Ok((edit.mode_session_id, edit.draft_version, prepared, frame)),
                                        None => Err(ExtractColorTargetResponse::NoFrame),
                                    },
                                }
                            }
                        } else {
                            Err(ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode)))
                        };
                        match guarded {
                            Err(response) => { finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(response).expect("ExtractColorTarget requester dropped response"); }
                            Ok((mode_session_id, draft_version, prepared, frame)) => {
                                let existing_stage_id = prepared.existing_stage_id.clone();
                                let expected_operator_id = prepared.expected_operator_id.clone();
                                pending_command = Some(PendingCommand::ExtractColor { command_seq, respond, mode_session_id, draft_version, existing_stage_id, expected_operator_id });
                                let authoring = Arc::clone(&authoring);
                                scheme_task = Some(tokio::task::spawn_blocking(move || InternalMessage::ColorTargetExtracted { command_seq, result: authoring.extract_color(AuthoringContext { mode_session_id, draft_version, frame }, prepared) }));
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
                            } else if let ShapeExtractionSource::ExistingStage { stage_id, .. } = &source {
                                if !edit.draft_config.stages.iter().any(|stage| stage.stage_id == *stage_id) {
                                    Err(ExtractShapeTemplateResponse::StageNotFound(stage_id.clone()))
                                } else {
                                    prepare_shape_request(&*authoring, edit, &source, &latest_frame)
                                }
                            } else {
                                prepare_shape_request(&*authoring, edit, &source, &latest_frame)
                            }
                        } else {
                            Err(ExtractShapeTemplateResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractShapeTemplate, app_state.mode(), AppMode::EditMode)))
                        };
                        match guarded {
                            Err(response) => { finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(response).expect("ExtractShapeTemplate requester dropped response"); }
                            Ok((mode_session_id, draft_version, prepared, frame)) => {
                                let source_stage_id = prepared.source_stage_id.clone();
                                let expected_operator_id = prepared.expected_operator_id.clone();
                                pending_command = Some(PendingCommand::ExtractShape { command_seq, respond, mode_session_id, draft_version, source_stage_id, expected_operator_id });
                                let authoring = Arc::clone(&authoring);
                                scheme_task = Some(tokio::task::spawn_blocking(move || InternalMessage::ShapeTemplateExtracted { command_seq, result: authoring.extract_shape(AuthoringContext { mode_session_id, draft_version, frame }, prepared) }));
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
                            let revision = increment_version(edit.draft_config.revision, "scheme revision exhausted");
                            let draft_version = increment_version(edit.draft_version, "draft_version exhausted");
                            let mut saved_config = edit.draft_config.clone();
                            saved_config.revision = revision;
                            let path = edit.config_path.clone();
                            pending_command = Some(PendingCommand::Save { command_seq, respond, saved_config: saved_config.clone(), draft_version });
                            let manager = scheme_manager.clone();
                            scheme_task = Some(tokio::spawn(async move {
                                InternalMessage::DraftSaved { command_seq, result: manager.save_draft(path, saved_config).await }
                            }));
                        } else {
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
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
                            finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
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
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(result).expect("StartProductionInspection requester dropped response");
                    }
                    Command::ReturnHome(respond) => {
                        authoring_candidate.clear();
                        if let Some(mode_session_id) = app_state.mode_session_id() {
                            let camera_session = active_camera_session
                                .take()
                                .expect("active mode has no camera session");
                            pending_command = Some(PendingCommand::ReturnHome {
                                command_seq,
                                respond,
                                mode_session_id,
                            });
                            scheme_task = Some(tokio::spawn(async move {
                                let camera_client = camera_session.client.clone();
                                assert_eq!(
                                    camera_client.stop().await,
                                    crate::camera::message::StopCameraResponse::CameraStopped
                                );
                                camera_session
                                    .shutdown
                                    .finish(camera_session.completion)
                                    .await;
                                InternalMessage::CameraSessionStopped { command_seq }
                            }));
                        } else {
                            assert!(
                                active_camera_session.is_none(),
                                "Home unexpectedly retained an active camera session"
                            );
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
                    (PendingCommand::Enumerate { respond, .. }, InternalMessage::CameraDevicesEnumerated { result, .. }) => {
                        let response = match result {
                            Ok(devices) => EnumerateCameraDevicesResponse::Devices(devices),
                            Err(error) => EnumerateCameraDevicesResponse::EnumerationFailed(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnumerateCameraDevices requester dropped response");
                    }
                    (PendingCommand::EnterEdit { respond, .. }, InternalMessage::EditPrepared { result, .. }) => {
                        let response = match result {
                            Ok(prepared) => {
                                assert!(active_camera_session.is_none(), "Home unexpectedly retained an active camera session");
                                let id = mode_sessions.next();
                                app_state = AppState::EditMode(EditMode { mode_session_id: id, config_path: prepared.loaded.config_path, draft_config: prepared.loaded.config, draft_version: 0, presentation: None });
                                camera_projection = prepared.camera.client.projection();
                                active_camera_session = Some(prepared.camera);
                                EnterEditModeResponse::EnteredEditMode(id)
                            }
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic })) => EnterEditModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigInvalid { location, code, diagnostic })) => EnterEditModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(ModePreparationError::Scheme(error)) => panic!("edit load returned unrelated error: {error:?}"),
                            Err(ModePreparationError::Camera(error)) => EnterEditModeResponse::CameraOpenFailed(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterEditMode requester dropped response");
                    }
                    (PendingCommand::EnterProduction { respond, .. }, InternalMessage::ProductionPrepared { result, .. }) => {
                        let response = match result {
                            Ok(prepared) => {
                                assert!(active_camera_session.is_none(), "Home unexpectedly retained an active camera session");
                                let id = mode_sessions.next();
                                app_state = AppState::ProductionMode(ProductionMode { mode_session_id: id, config_path: prepared.loaded.config_path, loaded_config: prepared.loaded.config, production_plan: prepared.loaded.plan, presentation: None });
                                camera_projection = prepared.camera.client.projection();
                                active_camera_session = Some(prepared.camera);
                                EnterProductionModeResponse::EnteredProductionMode(id)
                            }
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigLoadFailed { config_path, phase, diagnostic })) => EnterProductionModeResponse::ConfigLoadFailed { config_path, phase, diagnostic },
                            Err(ModePreparationError::Scheme(AppCommandError::ConfigInvalid { location, code, diagnostic })) => EnterProductionModeResponse::ConfigInvalid { location, code, diagnostic },
                            Err(ModePreparationError::Scheme(error)) => panic!("production load returned unrelated error: {error:?}"),
                            Err(ModePreparationError::Camera(error)) => EnterProductionModeResponse::CameraOpenFailed(error),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("EnterProductionMode requester dropped response");
                    }
                    (PendingCommand::Validate { respond, .. }, InternalMessage::DraftValidated { result, .. }) => {
                        let response = match result { Ok(()) => ValidateDraftResponse::DraftValid, Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => ValidateDraftResponse::ConfigInvalid { location, code, diagnostic }, Err(error) => panic!("validation returned unrelated error: {error:?}") };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ValidateDraft requester dropped response");
                    }
                    (PendingCommand::Save { respond, saved_config, draft_version, .. }, InternalMessage::DraftSaved { result, .. }) => {
                        let response = match result {
                            Ok(()) => { authoring_candidate.clear(); let AppState::EditMode(edit) = &mut app_state else { panic!("save completion outside EditMode") }; edit.draft_config = saved_config; edit.draft_version = draft_version; SaveDraftResponse::DraftSaved { scheme_id: edit.draft_config.scheme_id.clone(), revision: edit.draft_config.revision, draft_version } }
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => SaveDraftResponse::ConfigInvalid { location, code, diagnostic },
                            Err(AppCommandError::ConfigSaveFailed { config_path, phase, diagnostic }) => SaveDraftResponse::ConfigSaveFailed { config_path, phase, diagnostic },
                            Err(error) => panic!("save returned unrelated error: {error:?}"),
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("SaveDraft requester dropped response");
                    }
                    (PendingCommand::Test { respond, mode_session_id, .. }, InternalMessage::TestPlanBuilt { result, .. }) => {
                        let response = match result {
                            Err(AppCommandError::ConfigInvalid { location, code, diagnostic }) => StartTestInspectionResponse::ConfigInvalid { location, code, diagnostic },
                            Err(error) => panic!("test plan returned unrelated error: {error:?}"),
                            Ok(plan) => if let Some(frame) = latest_frame.latest() { match inspection.submit(SubmitInspection { mode_session_id, inspection_kind: InspectionKind::Test, frame, plan }).await { SubmitInspectionResponse::Accepted(metadata) => StartTestInspectionResponse::InspectionAccepted(metadata), SubmitInspectionResponse::Busy(metadata) => StartTestInspectionResponse::Busy(metadata) } } else { StartTestInspectionResponse::NoFrame },
                        };
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("StartTestInspection requester dropped response");
                    }
                    (PendingCommand::ExtractColor { respond, mode_session_id, draft_version, existing_stage_id, expected_operator_id, .. }, InternalMessage::ColorTargetExtracted { result, .. }) => {
                        let response = if lifecycle != ApplicationLifecycle::Running {
                            ExtractColorTargetResponse::ShuttingDown
                        } else if let AppState::EditMode(edit) = &app_state {
                            if edit.mode_session_id != mode_session_id {
                                ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                            } else if edit.draft_version != draft_version {
                                ExtractColorTargetResponse::DraftVersionConflict { expected: draft_version, actual: edit.draft_version }
                            } else if let Some(stage_id) = existing_stage_id.as_ref() {
                                match edit.draft_config.stages.iter().find(|stage| stage.stage_id == *stage_id) {
                                    None => ExtractColorTargetResponse::StageNotFound(stage_id.clone()),
                                    Some(stage) if stage.operator_id != expected_operator_id => ExtractColorTargetResponse::OperatorMismatch { stage_id: stage_id.clone(), actual_operator_id: stage.operator_id.clone() },
                                    Some(_) => match result { Ok(candidate) => ExtractColorTargetResponse::Candidate(candidate), Err(error) => ExtractColorTargetResponse::ExtractionFailed(error) },
                                }
                            } else { match result { Ok(candidate) => ExtractColorTargetResponse::Candidate(candidate), Err(error) => ExtractColorTargetResponse::ExtractionFailed(error) } }
                        } else {
                            ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                        };
                        if let ExtractColorTargetResponse::Candidate(candidate) = &response { authoring_candidate.register(candidate.token()); }
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractColorTarget requester dropped response");
                    }
                    (PendingCommand::ExtractShape { respond, mode_session_id, draft_version, source_stage_id, expected_operator_id, .. }, InternalMessage::ShapeTemplateExtracted { result, .. }) => {
                        let response = if lifecycle != ApplicationLifecycle::Running { ExtractShapeTemplateResponse::ShuttingDown }
                        else if let AppState::EditMode(edit) = &app_state {
                            if edit.mode_session_id != mode_session_id { ExtractShapeTemplateResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractShapeTemplate, app_state.mode(), AppMode::EditMode)) }
                            else if edit.draft_version != draft_version { ExtractShapeTemplateResponse::DraftVersionConflict { expected: draft_version, actual: edit.draft_version } }
                            else if let Some(stage_id) = source_stage_id.as_ref() {
                                match edit.draft_config.stages.iter().find(|stage| stage.stage_id == *stage_id) {
                                    None => ExtractShapeTemplateResponse::StageNotFound(stage_id.clone()),
                                    Some(stage) if stage.operator_id != expected_operator_id => ExtractShapeTemplateResponse::OperatorMismatch { stage_id: stage_id.clone(), actual_operator_id: stage.operator_id.clone() },
                                    Some(_) => match result { Ok(candidate) => ExtractShapeTemplateResponse::Candidate(candidate), Err(error) => shape_failure_response(error) },
                                }
                            } else { match result { Ok(candidate) => ExtractShapeTemplateResponse::Candidate(candidate), Err(error) => shape_failure_response(error) } }
                        } else { ExtractShapeTemplateResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractShapeTemplate, app_state.mode(), AppMode::EditMode)) };
                        if let ExtractShapeTemplateResponse::Candidate(candidate) = &response { authoring_candidate.register(candidate.token()); }
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractShapeTemplate requester dropped response");
                    }
                    (PendingCommand::ReturnHome { respond, mode_session_id, .. }, InternalMessage::CameraSessionStopped { .. }) => {
                        camera.store.clear();
                        app_state = AppState::Home(Home);
                        inactive_camera_projection.send_replace(CameraActorProjection::NotStarted);
                        camera_projection = inactive_camera_projection.subscribe();
                        camera_projection_open = true;
                        publish(
                            &snapshots,
                            &presentation_registry,
                            lifecycle,
                            &app_state,
                            *camera_projection.borrow_and_update(),
                            &inspection_projection.borrow(),
                            command_status,
                        );
                        inspection.cancel_for_session(CancelInspectionForSession { mode_session_id });
                        finish(&snapshots, &presentation_registry, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(ReturnHomeResponse::ReturnedHome).expect("ReturnHome requester dropped response");
                    }
                    _ => panic!("background completion type mismatch"),
                }
            }
            changed = camera_projection.changed(), if camera_projection_open => {
                if changed.is_err() {
                    assert!(
                        matches!(pending_command, Some(PendingCommand::ReturnHome { .. })),
                        "camera projection sender closed unexpectedly"
                    );
                    camera_projection_open = false;
                } else {
                    publish(&snapshots, &presentation_registry, lifecycle, &app_state, *camera_projection.borrow_and_update(), &inspection_projection.borrow(), command_status);
                }
            }
            changed = inspection_projection.changed() => {
                changed.expect("inspection projection sender closed unexpectedly");
                publish(&snapshots, &presentation_registry, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow_and_update(), command_status);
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
                        publish(&snapshots, &presentation_registry, lifecycle, &app_state, *camera_projection.borrow(), &inspection_projection.borrow(), command_status);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::authoring::ShapeExtractionFailure as F;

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
