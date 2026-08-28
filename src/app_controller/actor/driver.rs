//! Application driver: the serialized foreground-command loop and shutdown path.

use super::*;

use super::super::message::AppCommandKind;
use super::super::state::{EditMode, Home, ProductionMode};
use super::shutdown::run_shutdown;
use crate::camera::message::StartCameraResponse;
use crate::domain::id::CommandSeqGenerator;
use tracing::info;

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_driver(
    camera: CameraActorClient,
    scheme_manager: SchemeManager,
    latest_frame: LatestFrameReader,
    inspection: Arc<dyn InspectionCommands>,
    extraction: Arc<dyn ColorExtraction>,
    shape_extraction: Arc<dyn ShapeExtraction>,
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
    info!("application running");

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
                                        let version = increment_version(edit.draft_version, "draft_version exhausted");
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
                    Command::ExtractColorTarget {
                        expected_draft_version,
                        stage_id,
                        respond,
                    } => {
                        let guarded = if lifecycle != ApplicationLifecycle::Running {
                            Err(ExtractColorTargetResponse::ShuttingDown)
                        } else if let AppState::EditMode(edit) = &app_state {
                            if expected_draft_version != edit.draft_version {
                                Err(ExtractColorTargetResponse::DraftVersionConflict {
                                    expected: expected_draft_version,
                                    actual: edit.draft_version,
                                })
                            } else if let Some(stage) = edit
                                .draft_config
                                .stages
                                .iter()
                                .find(|stage| stage.stage_id == stage_id)
                            {
                                if stage.operator_id.as_str() != "color_mean_match" {
                                    Err(ExtractColorTargetResponse::OperatorMismatch {
                                        stage_id: stage_id.clone(),
                                        actual_operator_id: stage.operator_id.clone(),
                                    })
                                } else if let Some(frame) = latest_frame.latest() {
                                    let roi = crate::scheme::operators::color_mean_match::parse_validated(
                                        &stage.parameters,
                                    ).roi;
                                    Ok((edit.mode_session_id, edit.draft_version, roi, frame))
                                } else {
                                    Err(ExtractColorTargetResponse::NoFrame)
                                }
                            } else {
                                Err(ExtractColorTargetResponse::StageNotFound(stage_id.clone()))
                            }
                        } else {
                            Err(ExtractColorTargetResponse::InvalidMode(invalid_mode(
                                AppCommandKind::ExtractColorTarget,
                                app_state.mode(),
                                AppMode::EditMode,
                            )))
                        };
                        match guarded {
                            Err(response) => {
                                finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                                respond.send(response).expect("ExtractColorTarget requester dropped response");
                            }
                            Ok((mode_session_id, draft_version, roi, frame)) => {
                                pending_command = Some(PendingCommand::ExtractColor {
                                    command_seq,
                                    respond,
                                    mode_session_id,
                                    draft_version,
                                    stage_id,
                                    roi,
                                    frame: Arc::clone(&frame),
                                });
                                let extraction = Arc::clone(&extraction);
                                scheme_task = Some(tokio::task::spawn_blocking(move || {
                                    InternalMessage::ColorTargetExtracted {
                                        command_seq,
                                        result: extraction.measure(&frame, roi),
                                    }
                                }));
                            }
                        }
                    }
                    Command::ExtractShapeTemplate { expected_draft_version, source, respond } => {
                        let guarded = if lifecycle != ApplicationLifecycle::Running {
                            Err(ExtractShapeTemplateResponse::ShuttingDown)
                        } else if let AppState::EditMode(edit) = &app_state {
                            if expected_draft_version != edit.draft_version {
                                Err(ExtractShapeTemplateResponse::DraftVersionConflict { expected: expected_draft_version, actual: edit.draft_version })
                            } else {
                                let (stage_id, roi, preprocessing) = match &source {
                                    ShapeExtractionSource::NewStage { search_roi, preprocessing } => (None, *search_roi, *preprocessing),
                                    ShapeExtractionSource::ExistingStage { stage_id, search_roi, preprocessing } => {
                                        match edit.draft_config.stages.iter().find(|stage| stage.stage_id == *stage_id) {
                                            None => { finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(ExtractShapeTemplateResponse::StageNotFound(stage_id.clone())).expect("ExtractShapeTemplate requester dropped response"); continue; }
                                            Some(stage) if stage.operator_id.as_str() != "shape_template_match" => { finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(ExtractShapeTemplateResponse::OperatorMismatch { stage_id: stage_id.clone(), actual_operator_id: stage.operator_id.clone() }).expect("ExtractShapeTemplate requester dropped response"); continue; }
                                            Some(_) => (Some(stage_id.clone()), *search_roi, *preprocessing),
                                        }
                                    }
                                };
                                let thresholds = crate::shape::preprocess::EdgeThresholds { low: preprocessing.low_threshold, high: preprocessing.high_threshold };
                                match crate::shape::preprocess::validate_extraction_inputs(roi, thresholds) {
                                    Err(crate::shape::preprocess::ExtractionError::InvalidRoiEdge) => Err(ExtractShapeTemplateResponse::InvalidRoi),
                                    Err(crate::shape::preprocess::ExtractionError::InvalidThresholds) => Err(ExtractShapeTemplateResponse::InvalidThresholds),
                                    Err(error) => panic!("logical shape validation returned unrelated error: {error:?}"),
                                    Ok(()) => match latest_frame.latest() {
                                        Some(frame) => Ok((edit.mode_session_id, edit.draft_version, stage_id, roi, preprocessing, thresholds, frame)),
                                        None => Err(ExtractShapeTemplateResponse::NoFrame),
                                    },
                                }
                            }
                        } else {
                            Err(ExtractShapeTemplateResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractShapeTemplate, app_state.mode(), AppMode::EditMode)))
                        };
                        match guarded {
                            Err(response) => { finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status); respond.send(response).expect("ExtractShapeTemplate requester dropped response"); }
                            Ok((mode_session_id, draft_version, source_stage_id, roi, preprocessing, thresholds, frame)) => {
                                pending_command = Some(PendingCommand::ExtractShape { command_seq, respond, mode_session_id, draft_version, source_stage_id, roi, preprocessing, frame: Arc::clone(&frame) });
                                let extraction = Arc::clone(&shape_extraction);
                                scheme_task = Some(tokio::task::spawn_blocking(move || InternalMessage::ShapeTemplateExtracted { command_seq, result: extraction.extract(&frame, roi, thresholds) }));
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
                            finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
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
                let message = background_completion(completion);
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
                    (PendingCommand::ExtractColor { respond, mode_session_id, draft_version, stage_id, roi, frame, .. }, InternalMessage::ColorTargetExtracted { result, .. }) => {
                        let response = if lifecycle != ApplicationLifecycle::Running {
                            ExtractColorTargetResponse::ShuttingDown
                        } else if let AppState::EditMode(edit) = &app_state {
                            if edit.mode_session_id != mode_session_id {
                                ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                            } else if edit.draft_version != draft_version {
                                ExtractColorTargetResponse::DraftVersionConflict { expected: draft_version, actual: edit.draft_version }
                            } else if let Some(stage) = edit.draft_config.stages.iter().find(|stage| stage.stage_id == stage_id) {
                                if stage.operator_id.as_str() != "color_mean_match" {
                                    ExtractColorTargetResponse::OperatorMismatch { stage_id: stage_id.clone(), actual_operator_id: stage.operator_id.clone() }
                                } else {
                                    match result {
                                        ColorMeasurementOutcome::Completed(measurement) => ExtractColorTargetResponse::Candidate(super::super::message::ColorTargetCandidate {
                                            mode_session_id,
                                            source_draft_version: draft_version,
                                            source_frame_id: frame.frame_id(),
                                            source_frame: frame,
                                            stage_id,
                                            source_roi: roi,
                                            mean_r: measurement.mean_r,
                                            mean_g: measurement.mean_g,
                                            mean_b: measurement.mean_b,
                                            target_h_deg: measurement.mean_h_deg,
                                            target_s: measurement.mean_s,
                                            target_v: measurement.mean_v,
                                            pixel_count: measurement.pixel_count,
                                        }),
                                        ColorMeasurementOutcome::Failed(error) => ExtractColorTargetResponse::ExtractionFailed(error),
                                        ColorMeasurementOutcome::Cancelled => panic!("uncancellable color extraction was cancelled"),
                                    }
                                }
                            } else {
                                ExtractColorTargetResponse::StageNotFound(stage_id)
                            }
                        } else {
                            ExtractColorTargetResponse::InvalidMode(invalid_mode(AppCommandKind::ExtractColorTarget, app_state.mode(), AppMode::EditMode))
                        };
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractColorTarget requester dropped response");
                    }
                    (PendingCommand::ExtractShape { respond, mode_session_id, draft_version, source_stage_id, roi, preprocessing, frame, .. }, InternalMessage::ShapeTemplateExtracted { result, .. }) => {
                        let response = shape_completion_response(
                            lifecycle,
                            &app_state,
                            result,
                            mode_session_id,
                            draft_version,
                            source_stage_id,
                            roi,
                            preprocessing,
                            frame,
                        );
                        finish(&snapshots, lifecycle, &app_state, &camera_projection, &inspection_projection, &mut command_status);
                        respond.send(response).expect("ExtractShapeTemplate requester dropped response");
                    }
                    _ => panic!("background completion type mismatch"),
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
pub(super) fn shape_completion_response(
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    result: crate::shape::preprocess::ExtractionOutcome,
    mode_session_id: crate::domain::id::ModeSessionId,
    draft_version: u64,
    source_stage_id: Option<crate::domain::id::StageId>,
    roi: crate::scheme::NormalizedRoi,
    preprocessing: ShapePreprocessing,
    frame: Arc<crate::domain::frame::Frame>,
) -> ExtractShapeTemplateResponse {
    if lifecycle != ApplicationLifecycle::Running {
        ExtractShapeTemplateResponse::ShuttingDown
    } else if let AppState::EditMode(edit) = app_state {
        if edit.mode_session_id != mode_session_id {
            ExtractShapeTemplateResponse::InvalidMode(invalid_mode(
                AppCommandKind::ExtractShapeTemplate,
                app_state.mode(),
                AppMode::EditMode,
            ))
        } else if edit.draft_version != draft_version {
            ExtractShapeTemplateResponse::DraftVersionConflict {
                expected: draft_version,
                actual: edit.draft_version,
            }
        } else if let Some(stage_id) = &source_stage_id {
            match edit
                .draft_config
                .stages
                .iter()
                .find(|stage| stage.stage_id == *stage_id)
            {
                None => ExtractShapeTemplateResponse::StageNotFound(stage_id.clone()),
                Some(stage) if stage.operator_id.as_str() != "shape_template_match" => {
                    ExtractShapeTemplateResponse::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    }
                }
                Some(_) => shape_response(
                    result,
                    mode_session_id,
                    draft_version,
                    source_stage_id,
                    roi,
                    preprocessing,
                    frame,
                ),
            }
        } else {
            shape_response(
                result,
                mode_session_id,
                draft_version,
                source_stage_id,
                roi,
                preprocessing,
                frame,
            )
        }
    } else {
        ExtractShapeTemplateResponse::InvalidMode(invalid_mode(
            AppCommandKind::ExtractShapeTemplate,
            app_state.mode(),
            AppMode::EditMode,
        ))
    }
}

pub(super) fn shape_response(
    result: crate::shape::preprocess::ExtractionOutcome,
    mode_session_id: crate::domain::id::ModeSessionId,
    draft_version: u64,
    source_stage_id: Option<crate::domain::id::StageId>,
    roi: crate::scheme::NormalizedRoi,
    preprocessing: ShapePreprocessing,
    frame: Arc<crate::domain::frame::Frame>,
) -> ExtractShapeTemplateResponse {
    use crate::shape::{preprocess::ExtractionError, template::TemplateError};
    match result {
        crate::shape::preprocess::ExtractionOutcome::Completed(extraction) => {
            ExtractShapeTemplateResponse::Candidate(super::super::message::ShapeTemplateCandidate {
                mode_session_id,
                source_draft_version: draft_version,
                source_frame_id: frame.frame_id(),
                source_frame: frame,
                optional_source_stage_id: source_stage_id,
                search_roi: roi,
                preprocessing,
                template: extraction.template,
                template_bounds: extraction.template_bounds,
                edge_count: extraction.edge_count,
                edge_density: extraction.edge_density,
            })
        }
        crate::shape::preprocess::ExtractionOutcome::Cancelled => {
            panic!("uncancellable shape extraction was cancelled")
        }
        crate::shape::preprocess::ExtractionOutcome::Failed(error) => match error {
            ExtractionError::InvalidRoiEdge
            | ExtractionError::RoiEdgeOutOfBounds
            | ExtractionError::EmptyRasterizedRoi => ExtractShapeTemplateResponse::InvalidRoi,
            ExtractionError::InvalidThresholds => ExtractShapeTemplateResponse::InvalidThresholds,
            ExtractionError::NoEdges => ExtractShapeTemplateResponse::NoEdges,
            ExtractionError::TooFewEdges => ExtractShapeTemplateResponse::TooFewEdges,
            ExtractionError::TooManyEdges => ExtractShapeTemplateResponse::TooManyEdges,
            ExtractionError::EdgesTouchRoiBoundary => {
                ExtractShapeTemplateResponse::EdgesTouchRoiBoundary
            }
            ExtractionError::DimensionsExceeded
            | ExtractionError::ArithmeticOverflow
            | ExtractionError::CoordinateOutOfBounds
            | ExtractionError::Template(
                TemplateError::InvalidWidth
                | TemplateError::InvalidHeight
                | TemplateError::PixelCountExceeded
                | TemplateError::TooManyEdgePoints
                | TemplateError::PointOutOfBounds,
            ) => ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ExtractionError::Template(TemplateError::TooFewEdgePoints) => {
                ExtractShapeTemplateResponse::TooFewEdges
            }
            ExtractionError::Template(
                TemplateError::PointsNotStrictlyOrdered | TemplateError::IntegrityMismatch,
            ) => ExtractShapeTemplateResponse::ExtractionFailed,
        },
    }
}

fn increment_version(version: u64, exhausted_message: &'static str) -> u64 {
    version.checked_add(1).expect(exhausted_message)
}

pub(super) fn background_completion(
    completion: Result<InternalMessage, tokio::task::JoinError>,
) -> InternalMessage {
    completion.unwrap_or_else(|error| panic!("background waiting task failed: {error}"))
}

#[cfg(test)]
mod version_tests {
    use super::increment_version;

    #[test]
    fn draft_version_and_scheme_revision_exhaustion_are_fatal() {
        for message in ["draft_version exhausted", "scheme revision exhausted"] {
            assert!(std::panic::catch_unwind(|| increment_version(u64::MAX, message)).is_err());
        }
    }
}
