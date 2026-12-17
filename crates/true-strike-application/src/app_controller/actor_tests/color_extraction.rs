use super::*;
use crate::app_controller::snapshot::Screen;

use std::sync::{Condvar, Mutex};

use crate::scheme::operators::color_measurement::{
    ColorMeasurementError, ColorMeasurementOutcome, RoiColorMeasurement,
};

pub(super) const COLOR_STAGE: &[u8] = br#"{
    "format_version": 3,
    "scheme_id": "extract",
    "revision": 1,
    "name": "Extract",
    "channels":[{"channel_id":"main","display_name":"Main","stages": [{"stage_id":"color","display_name":"Color","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"target":{"h_deg":0.0,"s":0.0,"v":0.0},"tolerance":{"h_deg":15.0,"s":0.1,"v":0.1}}}]}],
    "decision_rule": {"kind":"always_pass"}
}"#;

fn stage_id() -> crate::domain::id::StageId {
    crate::domain::id::StageId::new("color").unwrap()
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

struct ControlledExtraction {
    gate: Arc<Gate>,
    outcome: Option<ColorMeasurementOutcome>,
    thread: Arc<Mutex<Option<std::thread::ThreadId>>>,
    panic: bool,
}

impl ColorExtraction for ControlledExtraction {
    fn measure(&self, frame: &Frame, roi: crate::scheme::NormalizedRoi) -> ColorMeasurementOutcome {
        *self.thread.lock().unwrap() = Some(std::thread::current().id());
        self.gate.arrive_and_wait();
        assert!(!self.panic, "injected extraction panic");
        let _ = (frame, roi);
        self.outcome.unwrap_or_else(scripted_measurement)
    }
}

type ControlledParts = (
    Arc<dyn ColorExtraction>,
    Arc<Gate>,
    Arc<Mutex<Option<std::thread::ThreadId>>>,
);

fn controlled(outcome: Option<ColorMeasurementOutcome>, panic: bool) -> ControlledParts {
    let gate = Arc::new(Gate::default());
    let thread = Arc::new(Mutex::new(None));
    (
        Arc::new(ControlledExtraction {
            gate: Arc::clone(&gate),
            outcome,
            thread: Arc::clone(&thread),
            panic,
        }),
        gate,
        thread,
    )
}

fn scripted_measurement() -> ColorMeasurementOutcome {
    ColorMeasurementOutcome::Completed(RoiColorMeasurement {
        mean_r: 64.0 / 255.0,
        mean_g: 64.0 / 255.0,
        mean_b: 64.0 / 255.0,
        mean_h_deg: 0.0,
        mean_s: 0.0,
        mean_v: 64.0 / 255.0,
        pixel_count: 1,
    })
}

async fn enter_color(app: &AppControllerClient) -> (tempfile::NamedTempFile, ModeSessionId) {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), COLOR_STAGE).unwrap();
    let session = enter_edit::enter_with_camera(app, file.path()).await;
    (file, session)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guards_are_ordered_and_business_failures_leave_authoritative_state_unchanged() {
    let (mut app, camera, barrier, _writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    assert!(matches!(
        app.client.extract_color_target(99, stage_id()).await,
        ExtractColorTargetResponse::InvalidMode(_)
    ));
    let (file, _) = enter_color(&app.client).await;
    let before_file = std::fs::read(file.path()).unwrap();
    let before = format!("{:?}", app.snapshots.borrow().screen);
    assert!(matches!(
        app.client.extract_color_target(99, stage_id()).await,
        ExtractColorTargetResponse::DraftVersionConflict {
            expected: 99,
            actual: 0
        }
    ));
    assert!(matches!(
        app.client
            .extract_color_target(0, crate::domain::id::StageId::new("missing").unwrap())
            .await,
        ExtractColorTargetResponse::StageNotFound(_)
    ));
    assert_eq!(
        app.client.extract_color_target(0, stage_id()).await,
        ExtractColorTargetResponse::NoFrame
    );
    assert_eq!(before, format!("{:?}", app.snapshots.borrow().screen));
    assert_eq!(before_file, std::fs::read(file.path()).unwrap());
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn operator_mismatch_precedes_frame_access_and_changes_no_state() {
    let mut descriptor = crate::scheme::operators::color_mean_match::descriptor();
    descriptor.config.operator_id = crate::domain::id::OperatorId::new("other").unwrap();
    for error in &mut descriptor.parameter_error_codes {
        error.code = error
            .code
            .replace("operator.color_mean_match.", "operator.other.");
    }
    let registry = OperatorRegistry::new(
        vec![descriptor],
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    );
    let manager = SchemeManager::from_registry(Arc::new(registry));
    let (mut app, camera, barrier, _writer, _inspection, _projection, _events) =
        recording_controller_with(manager, Arc::new(SharedColorExtraction));
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    let config = String::from_utf8(COLOR_STAGE.to_vec())
        .unwrap()
        .replace("color_mean_match", "other");
    std::fs::write(file.path(), config.as_bytes()).unwrap();
    enter_edit::enter_with_camera(&app.client, file.path()).await;
    let before = format!("{:?}", app.snapshots.borrow().screen);
    assert!(
        matches!(app.client.extract_color_target(0, stage_id()).await,
        ExtractColorTargetResponse::OperatorMismatch { actual_operator_id, .. } if actual_operator_id.as_str() == "other")
    );
    assert_eq!(before, format!("{:?}", app.snapshots.borrow().screen));
    assert_eq!(config.as_bytes(), std::fs::read(file.path()).unwrap());
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn waiting_keeps_executing_processes_events_pins_frame_and_preserves_fifo() {
    let (extraction, gate, worker_thread) = controlled(None, false);
    let (mut app, camera, barrier, writer, inspection, _projection, events) =
        recording_controller_with(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            extraction,
        );
    app.wait_until_running().await;
    let (file, session) = enter_color(&app.client).await;
    let source = frame(64);
    let weak = Arc::downgrade(&source);
    let source_id = source.frame_id();
    writer.publish(source);
    let client = app.client.clone();
    let extract = tokio::spawn(async move { client.extract_color_target(0, stage_id()).await });
    gate.wait_started().await;
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Executing {
            operation: ForegroundOperation::ExtractingColorTarget,
            ..
        }
    ));
    assert_ne!(
        worker_thread.lock().unwrap().unwrap(),
        std::thread::current().id()
    );

    let presentation_frame = frame(12);
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed(metadata(session, &presentation_frame), presentation_frame),
        })
        .unwrap();
    loop {
        if matches!(&app.snapshots.borrow().screen,
            crate::app_controller::snapshot::Screen::Edit(edit) if edit.presentation.is_some())
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    let (modify_respond, mut modify) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::ModifyDraft {
            expected_draft_version: 0,
            input: crate::app_controller::actor::editing::DraftInput::Mutation(
                DraftMutation::SetName("queued".into()),
            ),
            respond: modify_respond,
        })
        .await
        .unwrap();
    let (home_respond, mut home) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::ReturnHome(home_respond))
        .await
        .unwrap();
    assert!(matches!(
        modify.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert!(matches!(
        home.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));

    let replacement = frame(200);
    writer.publish(replacement);
    gate.release();
    let response = extract.await.unwrap();
    let ExtractColorTargetResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.token().frame_id(), source_id);
    assert_eq!(candidate.mean_r, 64.0 / 255.0);
    assert_eq!(candidate.target_h_deg, 0.0);
    assert_eq!(candidate.mean_g, 64.0 / 255.0);
    assert_eq!(candidate.mean_b, 64.0 / 255.0);
    assert_eq!(candidate.target_s, 0.0);
    assert_eq!(candidate.target_v, 64.0 / 255.0);
    assert_eq!(candidate.pixel_count, 1);
    assert_eq!(modify.await.unwrap(), ModifyDraftResponse::DraftModified(1));
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                snapshot.camera_status.get(&main_channel()),
                Some(CameraActorProjection::Stopping(_))
            )
        })
        .await
        .unwrap();
    barrier.release();
    assert_eq!(home.await.unwrap(), ReturnHomeResponse::ReturnedHome);
    assert!(inspection.requests.lock().unwrap().is_empty());
    assert_eq!(std::fs::read(file.path()).unwrap(), COLOR_STAGE);
    drop(candidate);
    assert!(weak.upgrade().is_none());
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn extraction_failure_is_closed_and_does_not_modify_state_or_file() {
    let failure = ColorMeasurementError::EmptyRasterizedRoi;
    let (extraction, gate, _) = controlled(Some(ColorMeasurementOutcome::Failed(failure)), false);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            extraction,
        );
    app.wait_until_running().await;
    let (file, _) = enter_color(&app.client).await;
    writer.publish(frame(1));
    let before = format!("{:?}", app.snapshots.borrow().screen);
    let client = app.client.clone();
    let task = tokio::spawn(async move { client.extract_color_target(0, stage_id()).await });
    gate.wait_started().await;
    gate.release();
    assert_eq!(
        task.await.unwrap(),
        ExtractColorTargetResponse::ExtractionFailed(
            crate::application::authoring::ColorExtractionFailure::EmptyRasterizedRoi
        )
    );
    assert_eq!(before, format!("{:?}", app.snapshots.borrow().screen));
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Idle
    ));
    assert_eq!(std::fs::read(file.path()).unwrap(), COLOR_STAGE);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn successful_response_observes_idle_and_preserves_draft_file_and_presentation() {
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let (file, _) = enter_color(&app.client).await;
    writer.publish(frame(32));
    let before = format!("{:?}", app.snapshots.borrow().screen);
    assert!(matches!(
        app.client.extract_color_target(0, stage_id()).await,
        ExtractColorTargetResponse::Candidate(_)
    ));
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Idle
    ));
    assert_eq!(before, format!("{:?}", app.snapshots.borrow().screen));
    assert_eq!(std::fs::read(file.path()).unwrap(), COLOR_STAGE);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_stage_source_extracts_without_an_existing_draft_stage() {
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(33));
    let new_stage_id = crate::domain::id::StageId::new("color_mean_match_2").unwrap();
    let roi = crate::scheme::NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let response = app
        .client
        .extract_color_target_from(
            0,
            ColorExtractionSource::NewStage {
                channel_id: main_channel(),
                stage_id: new_stage_id.clone(),
                roi,
            },
        )
        .await;
    let ExtractColorTargetResponse::Candidate(candidate) = response else {
        panic!("expected a new-stage color candidate")
    };
    assert_eq!(candidate.stage_id(), &new_stage_id);
    assert_eq!(candidate.source_roi, roi);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shutdown_stays_fifo_behind_blocked_extraction() {
    let (extraction, gate, _) = controlled(None, false);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            extraction,
        );
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let extract = tokio::spawn(async move { client.extract_color_target(0, stage_id()).await });
    gate.wait_started().await;
    let client = app.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
    tokio::task::yield_now().await;
    assert!(!shutdown.is_finished());
    gate.release();
    assert!(matches!(
        extract.await.unwrap(),
        ExtractColorTargetResponse::Candidate(_)
    ));
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(shutdown.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_measurement_panic_is_driver_fatal() {
    let (extraction, gate, _) = controlled(None, true);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            extraction,
        );
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let request = tokio::spawn(async move { client.extract_color_target(0, stage_id()).await });
    gate.wait_started().await;
    gate.release();
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(request.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}

#[tokio::test]
async fn cancelled_background_join_is_fatal_at_completion_boundary() {
    let task = tokio::spawn(async {
        InternalMessage::ColorTargetExtracted {
            command_seq: crate::domain::id::CommandSeqGenerator::new().next(),
            result: Err(crate::application::authoring::ColorExtractionFailure::NonFiniteResult),
        }
    });
    task.abort();
    let error = task.await.unwrap_err();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::driver::background_completion(Err(error))
    }));
    assert!(panic.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn token_confirmation_commits_once_and_preserves_non_target_parameters() {
    use crate::application::editing::EditRequest;
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(32));
    let before = match &app.snapshots.borrow().screen {
        Screen::Edit(screen) => screen.draft.channels[0].stages[0].clone(),
        _ => panic!(),
    };
    let ExtractColorTargetResponse::Candidate(candidate) =
        app.client.extract_color_target(0, stage_id()).await
    else {
        panic!();
    };
    let request = EditRequest::ConfirmColor {
        channel_id: main_channel(),
        token: candidate.token().clone(),
    };
    assert_eq!(
        app.client.edit_draft(0, request.clone()).await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(
        app.client.edit_draft(1, request).await,
        ModifyDraftResponse::ConfigInvalid { .. }
    ));
    let after = match &app.snapshots.borrow().screen {
        Screen::Edit(screen) => {
            assert_eq!(screen.draft.draft_version, 1);
            screen.draft.channels[0].stages[0].clone()
        }
        _ => panic!(),
    };
    let old = crate::builtin_operators::color_mean_match::parse_validated(&before.parameters);
    let new = crate::builtin_operators::color_mean_match::parse_validated(&after.parameters);
    assert_eq!(old.roi, new.roi);
    assert_eq!(old.tolerance, new.tolerance);
    assert_eq!(before.stage_id, after.stage_id);
    assert_eq!(before.display_name, after.display_name);
    assert_eq!(new.target.h_deg, candidate.target_h_deg);
    assert_eq!(new.target.s, candidate.target_s);
    assert_eq!(new.target.v, candidate.target_v);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_token_cannot_confirm_or_cancel_a_later_candidate_from_same_frame() {
    use crate::application::{authoring::CancelAuthoring, editing::EditRequest};
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(32));
    let ExtractColorTargetResponse::Candidate(first) =
        app.client.extract_color_target(0, stage_id()).await
    else {
        panic!();
    };
    assert!(
        app.client
            .cancel_authoring(CancelAuthoring::new(first.token().clone()))
            .await
    );
    let ExtractColorTargetResponse::Candidate(second) =
        app.client.extract_color_target(0, stage_id()).await
    else {
        panic!();
    };
    assert_ne!(first.token(), second.token());
    assert_eq!(first.token().frame_id(), second.token().frame_id());
    assert!(
        !app.client
            .cancel_authoring(CancelAuthoring::new(first.token().clone()))
            .await
    );
    assert!(matches!(
        app.client
            .edit_draft(
                0,
                EditRequest::ConfirmColor {
                    channel_id: main_channel(),
                    token: first.token().clone()
                }
            )
            .await,
        ModifyDraftResponse::ConfigInvalid { .. }
    ));
    assert_eq!(
        app.client
            .edit_draft(
                0,
                EditRequest::ConfirmColor {
                    channel_id: main_channel(),
                    token: second.token().clone()
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_color_confirmation_only_fills_form_then_insert_commits_once() {
    use crate::application::{
        authoring::ConfirmAuthoring,
        editing::{ColorEditorValues, EditRequest},
    };
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let (_file, _) = enter_color(&app.client).await;
    writer.publish(frame(32));
    let stage_id = crate::domain::id::StageId::new("new_color").unwrap();
    let roi = crate::scheme::NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let ExtractColorTargetResponse::Candidate(candidate) = app
        .client
        .extract_color_target_from(
            0,
            ColorExtractionSource::NewStage {
                channel_id: main_channel(),
                stage_id: stage_id.clone(),
                roi,
            },
        )
        .await
    else {
        panic!();
    };
    let request = ConfirmAuthoring::new(candidate.token().clone());
    assert_eq!(
        app.client
            .confirm_color_for_insert(request.clone())
            .await
            .unwrap(),
        candidate
    );
    assert!(app.client.confirm_color_for_insert(request).await.is_err());
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Edit(screen) = &snapshot.screen else {
            panic!();
        };
        assert_eq!(screen.draft.draft_version, 0);
        assert_eq!(screen.draft.channels[0].stages.len(), 1);
    }
    let values = ColorEditorValues {
        roi,
        target_h_deg: candidate.target_h_deg,
        target_s: candidate.target_s,
        target_v: candidate.target_v,
        tolerance_h_deg: 15.0,
        tolerance_s: 0.1,
        tolerance_v: 0.1,
    };
    assert_eq!(
        app.client
            .edit_draft(
                0,
                EditRequest::InsertColor {
                    channel_id: main_channel(),
                    operator_id: candidate.token().operator_id().clone(),
                    stage_id,
                    display_name: "New".into(),
                    before_stage_id: None,
                    values
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}
