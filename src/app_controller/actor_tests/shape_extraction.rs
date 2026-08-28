use super::*;

use std::sync::{Condvar, Mutex};

use crate::{
    app_controller::state::{EditMode, Home},
    scheme::NormalizedRoi,
    shape::{
        preprocess::{
            EdgeThresholds, ExtractionError, ExtractionOutcome, ShapeExtraction as Extraction,
            ShapeTemplateBounds,
        },
        template::{EdgePoint, ShapeTemplate, TemplateError},
    },
};

#[derive(Clone)]
struct FixedShapeExtraction(ExtractionOutcome);

const SHAPE_STAGE: &[u8] = br#"{
    "format_version":2,"scheme_id":"shape","revision":1,"name":"Shape",
    "stages":[{"stage_id":"shape","display_name":"Shape","operator_id":"shape_template_match","enabled":true,
    "parameters":{"roi":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"target":{"h_deg":0.0,"s":0.0,"v":0.0},"tolerance":{"h_deg":15.0,"s":0.1,"v":0.1}}}],
    "decision_rule":{"kind":"always_pass"}
}"#;

impl ShapeExtraction for FixedShapeExtraction {
    fn extract(&self, _: &Frame, _: NormalizedRoi, _: EdgeThresholds) -> ExtractionOutcome {
        self.0.clone()
    }
}

struct RecordingShapeExtraction {
    calls: Arc<Mutex<Vec<(NormalizedRoi, EdgeThresholds)>>>,
}

impl ShapeExtraction for RecordingShapeExtraction {
    fn extract(
        &self,
        _: &Frame,
        roi: NormalizedRoi,
        thresholds: EdgeThresholds,
    ) -> ExtractionOutcome {
        self.calls.lock().unwrap().push((roi, thresholds));
        ExtractionOutcome::Completed(extraction())
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

impl Gate {
    fn arrive_and_wait(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        while !state.1 {
            state = self.changed.wait(state).unwrap();
        }
    }

    async fn wait_started(&self) {
        while !self.state.lock().unwrap().0 {
            tokio::task::yield_now().await;
        }
    }

    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}

struct ControlledShapeExtraction {
    gate: Arc<Gate>,
    panic: bool,
}

impl ShapeExtraction for ControlledShapeExtraction {
    fn extract(&self, _: &Frame, _: NormalizedRoi, _: EdgeThresholds) -> ExtractionOutcome {
        self.gate.arrive_and_wait();
        assert!(!self.panic, "injected shape extraction panic");
        ExtractionOutcome::Completed(extraction())
    }
}

fn controlled(panic: bool) -> (Arc<dyn ShapeExtraction>, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    (
        Arc::new(ControlledShapeExtraction {
            gate: Arc::clone(&gate),
            panic,
        }),
        gate,
    )
}

fn roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.1,
        y: 0.2,
        width: 0.5,
        height: 0.6,
    }
}

fn preprocessing() -> ShapePreprocessing {
    ShapePreprocessing {
        low_threshold: 40,
        high_threshold: 80,
    }
}

fn extraction() -> Extraction {
    let points = (0..32).map(|x| EdgePoint { x, y: 0 }).collect();
    Extraction {
        template: ShapeTemplate::new(32, 1, points).unwrap(),
        template_bounds: ShapeTemplateBounds {
            min_x: 0,
            min_y: 0,
            max_x: 31,
            max_y: 0,
        },
        edge_count: 32,
        edge_density: 1.0,
    }
}

fn response_for(outcome: ExtractionOutcome) -> ExtractShapeTemplateResponse {
    super::driver::shape_response(
        outcome,
        crate::domain::id::ModeSessionIdGenerator::new().next(),
        3,
        None,
        roi(),
        preprocessing(),
        frame(8),
    )
}

#[test]
fn every_extraction_error_has_the_exact_closed_mapping_and_cancelled_is_fatal() {
    use ExtractShapeTemplateResponse as R;
    let cases = [
        (ExtractionError::InvalidRoiEdge, R::InvalidRoi),
        (ExtractionError::RoiEdgeOutOfBounds, R::InvalidRoi),
        (ExtractionError::EmptyRasterizedRoi, R::InvalidRoi),
        (ExtractionError::InvalidThresholds, R::InvalidThresholds),
        (ExtractionError::NoEdges, R::NoEdges),
        (ExtractionError::TooFewEdges, R::TooFewEdges),
        (ExtractionError::TooManyEdges, R::TooManyEdges),
        (
            ExtractionError::EdgesTouchRoiBoundary,
            R::EdgesTouchRoiBoundary,
        ),
        (
            ExtractionError::DimensionsExceeded,
            R::ResourceLimitExceeded,
        ),
        (
            ExtractionError::ArithmeticOverflow,
            R::ResourceLimitExceeded,
        ),
        (
            ExtractionError::CoordinateOutOfBounds,
            R::ResourceLimitExceeded,
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(response_for(ExtractionOutcome::Failed(error)), expected);
    }
    let template_cases = [
        (TemplateError::InvalidWidth, R::ResourceLimitExceeded),
        (TemplateError::InvalidHeight, R::ResourceLimitExceeded),
        (TemplateError::PixelCountExceeded, R::ResourceLimitExceeded),
        (TemplateError::TooFewEdgePoints, R::TooFewEdges),
        (TemplateError::TooManyEdgePoints, R::ResourceLimitExceeded),
        (TemplateError::PointOutOfBounds, R::ResourceLimitExceeded),
        (TemplateError::PointsNotStrictlyOrdered, R::ExtractionFailed),
        (TemplateError::IntegrityMismatch, R::ExtractionFailed),
    ];
    for (error, expected) in template_cases {
        assert_eq!(
            response_for(ExtractionOutcome::Failed(ExtractionError::Template(error))),
            expected
        );
    }
    assert!(std::panic::catch_unwind(|| response_for(ExtractionOutcome::Cancelled)).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_stage_round_trip_preserves_exact_candidate_source_metadata_and_data() {
    let expected = extraction();
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::new(Arc::new(OperatorRegistry::formal())),
            Arc::new(SharedColorExtraction),
            Arc::new(FixedShapeExtraction(ExtractionOutcome::Completed(
                expected.clone(),
            ))),
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let session = enter_edit::enter(&app.client, file.path()).await;
    let source = frame(42);
    let source_id = source.frame_id();
    writer.publish(Arc::clone(&source));
    let response = app
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::NewStage {
                search_roi: roi(),
                preprocessing: preprocessing(),
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.mode_session_id, session);
    assert_eq!(candidate.source_draft_version, 0);
    assert_eq!(candidate.source_frame_id, source_id);
    assert!(Arc::ptr_eq(&candidate.source_frame, &source));
    assert_eq!(candidate.optional_source_stage_id, None);
    assert_eq!(candidate.search_roi, roi());
    assert_eq!(candidate.preprocessing, preprocessing());
    assert_eq!(candidate.template, expected.template);
    assert_eq!(candidate.template_bounds, expected.template_bounds);
    assert_eq!(candidate.edge_count, expected.edge_count);
    assert_eq!(candidate.edge_density, expected.edge_density);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initial_guards_are_strictly_ordered_before_frame_access() {
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let invalid = ShapeExtractionSource::NewStage {
        search_roi: NormalizedRoi {
            x: -1.0,
            y: 0.0,
            width: 0.0,
            height: 1.0,
        },
        preprocessing: ShapePreprocessing {
            low_threshold: 200,
            high_threshold: 100,
        },
    };
    assert!(matches!(
        app.client.extract_shape_template(99, invalid.clone()).await,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter(&app.client, file.path()).await;
    assert!(matches!(
        app.client.extract_shape_template(99, invalid.clone()).await,
        ExtractShapeTemplateResponse::DraftVersionConflict { .. }
    ));
    assert_eq!(
        app.client.extract_shape_template(0, invalid).await,
        ExtractShapeTemplateResponse::InvalidRoi
    );
    let thresholds_only = ShapeExtractionSource::NewStage {
        search_roi: roi(),
        preprocessing: ShapePreprocessing {
            low_threshold: 200,
            high_threshold: 100,
        },
    };
    assert_eq!(
        app.client.extract_shape_template(0, thresholds_only).await,
        ExtractShapeTemplateResponse::InvalidThresholds
    );
    writer.publish(frame(1));
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_stage_success_uses_explicit_roi_and_thresholds() {
    let mut descriptor = crate::scheme::operators::color_mean_match::descriptor();
    descriptor.config.operator_id =
        crate::domain::id::OperatorId::new("shape_template_match").unwrap();
    for error in &mut descriptor.parameter_error_codes {
        error.code = error.code.replace(
            "operator.color_mean_match.",
            "operator.shape_template_match.",
        );
    }
    let manager = SchemeManager::new(Arc::new(OperatorRegistry::new(
        vec![descriptor],
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let shape = Arc::new(RecordingShapeExtraction {
        calls: Arc::clone(&calls),
    });
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(manager, Arc::new(SharedColorExtraction), shape);
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), SHAPE_STAGE).unwrap();
    enter_edit::enter(&app.client, file.path()).await;
    writer.publish(frame(3));
    let response = app
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::ExistingStage {
                stage_id: crate::domain::id::StageId::new("shape").unwrap(),
                search_roi: roi(),
                preprocessing: preprocessing(),
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(
        candidate
            .optional_source_stage_id
            .as_ref()
            .unwrap()
            .as_str(),
        "shape"
    );
    assert_eq!(candidate.search_roi, roi());
    assert_eq!(candidate.preprocessing, preprocessing());
    assert_eq!(
        *calls.lock().unwrap(),
        vec![(roi(), EdgeThresholds { low: 40, high: 80 })]
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn blocked_extraction_pins_frame_processes_events_preserves_fifo_and_state() {
    let (shape, gate) = controlled(false);
    let (mut app, camera, barrier, writer, _inspection, projection, events) =
        recording_controller_with_shape(
            SchemeManager::new(Arc::new(OperatorRegistry::formal())),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let session = enter_edit::enter(&app.client, file.path()).await;
    let source = frame(55);
    let weak = Arc::downgrade(&source);
    let source_id = source.frame_id();
    writer.publish(source);
    let before_file = std::fs::read(file.path()).unwrap();
    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Executing {
            operation: ForegroundOperation::ExtractingShapeTemplate,
            ..
        }
    ));
    let event_frame = frame(9);
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed(metadata(session, &event_frame), event_frame),
        })
        .unwrap();
    projection
        .send(InspectionActorProjection::Running(metadata(
            session,
            &frame(7),
        )))
        .unwrap();
    loop {
        if matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Edit(edit) if edit.presentation.is_some())
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    let waiting_state = format!("{:?}", app.snapshots.borrow().screen);
    let (respond, mut queued) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::ModifyDraft {
            expected_draft_version: 99,
            mutation: DraftMutation::SetName("must-not-apply".into()),
            respond,
        })
        .await
        .unwrap();
    assert!(matches!(
        queued.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    writer.publish(frame(200));
    gate.release();
    assert!(matches!(
        queued.await.unwrap(),
        ModifyDraftResponse::DraftVersionConflict {
            expected: 99,
            actual: 0
        }
    ));
    let response = request.await.unwrap();
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.source_frame_id, source_id);
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Idle
    ));
    assert_eq!(
        format!("{:?}", app.snapshots.borrow().screen),
        waiting_state
    );
    assert_eq!(std::fs::read(file.path()).unwrap(), before_file);
    drop(candidate);
    assert!(weak.upgrade().is_none());
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shutdown_queues_behind_blocked_shape_extraction() {
    let (shape, gate) = controlled(false);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::new(Arc::new(OperatorRegistry::formal())),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter(&app.client, file.path()).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let extraction = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    let client = app.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
    tokio::task::yield_now().await;
    assert!(!shutdown.is_finished());
    gate.release();
    assert!(matches!(
        extraction.await.unwrap(),
        ExtractShapeTemplateResponse::Candidate(_)
    ));
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(shutdown.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_shape_extraction_panic_is_driver_fatal() {
    let (shape, gate) = controlled(true);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::new(Arc::new(OperatorRegistry::formal())),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter(&app.client, file.path()).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    gate.release();
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(request.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}

fn completion_state(session: ModeSessionId, version: u64, config: &[u8]) -> AppState {
    AppState::EditMode(EditMode {
        mode_session_id: session,
        config_path: "synthetic.json".into(),
        draft_config: crate::scheme::codec::decode(config).unwrap(),
        draft_version: version,
        presentation: None,
    })
}

fn guarded_completion(
    state: &AppState,
    session: ModeSessionId,
    version: u64,
    stage: Option<crate::domain::id::StageId>,
) -> (ExtractShapeTemplateResponse, std::sync::Weak<Frame>) {
    let source = frame(99);
    let weak = Arc::downgrade(&source);
    let response = super::driver::shape_completion_response(
        ApplicationLifecycle::Running,
        state,
        ExtractionOutcome::Completed(extraction()),
        session,
        version,
        stage,
        roi(),
        preprocessing(),
        source,
    );
    (response, weak)
}

#[test]
fn completion_revalidation_is_ordered_and_releases_rejected_resources() {
    let sessions = crate::domain::id::ModeSessionIdGenerator::new();
    let accepted_session = sessions.next();
    let other_session = sessions.next();
    let stage = crate::domain::id::StageId::new("shape").unwrap();

    let non_edit = AppState::Home(Home);
    let (response, weak) = guarded_completion(&non_edit, accepted_session, 4, Some(stage.clone()));
    assert!(matches!(
        response,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    assert!(weak.upgrade().is_none());

    let state = completion_state(accepted_session, 4, SHAPE_STAGE);
    let (response, weak) = guarded_completion(&state, other_session, 3, Some(stage.clone()));
    assert!(matches!(
        response,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(&state, accepted_session, 3, Some(stage.clone()));
    assert_eq!(
        response,
        ExtractShapeTemplateResponse::DraftVersionConflict {
            expected: 3,
            actual: 4
        }
    );
    assert!(weak.upgrade().is_none());

    let removed = completion_state(accepted_session, 4, VALID_EMPTY);
    let (response, weak) = guarded_completion(&removed, accepted_session, 4, Some(stage.clone()));
    assert_eq!(
        response,
        ExtractShapeTemplateResponse::StageNotFound(stage.clone())
    );
    assert!(weak.upgrade().is_none());

    let mut changed = completion_state(accepted_session, 4, SHAPE_STAGE);
    let AppState::EditMode(edit) = &mut changed else {
        unreachable!()
    };
    edit.draft_config.stages[0].operator_id =
        crate::domain::id::OperatorId::new("changed").unwrap();
    let (response, weak) = guarded_completion(&changed, accepted_session, 4, Some(stage));
    assert!(
        matches!(response, ExtractShapeTemplateResponse::OperatorMismatch { actual_operator_id, .. } if actual_operator_id.as_str() == "changed")
    );
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(&removed, accepted_session, 4, None);
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert!(weak.upgrade().is_some());
    drop(candidate);
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(
        &state,
        accepted_session,
        4,
        Some(crate::domain::id::StageId::new("shape").unwrap()),
    );
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert!(weak.upgrade().is_some());
    drop(candidate);
    assert!(weak.upgrade().is_none());
}
