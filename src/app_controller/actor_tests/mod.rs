use super::*;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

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
        fake::{FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakePixelFormat, FakeSourceImage},
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionId, SchemeId},
        time::{SystemUtcClock, UtcTimestamp},
    },
    frame_store::{LatestFrameWriter, latest_frame_store},
    inspection::{
        presentation::{
            InspectionPresentation, InspectionPresentationOutcome, PresentationStageIdentity,
        },
        result::{
            DecisionRuleKind, InspectionCoreOutput, InspectionDecision, InspectionError,
            Visualization,
        },
    },
    scheme::OperatorRegistry,
};

const VALID_EMPTY: &[u8] = br#"{
        "format_version": 2,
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
        Arc::new(SharedColorExtraction),
        Arc::new(SharedShapeExtraction),
        projection_rx,
        events_rx,
        None,
    );
    (controller, camera, barrier, projection_tx, events_tx)
}

type RecordingController = (
    AppController,
    crate::camera::actor::CameraActor,
    FakeBarrier,
    LatestFrameWriter,
    Arc<RecordingInspection>,
    watch::Sender<InspectionActorProjection>,
    mpsc::UnboundedSender<InspectionEvent>,
);

fn recording_controller() -> RecordingController {
    recording_controller_with_shape(
        SchemeManager::new(Arc::new(OperatorRegistry::formal())),
        Arc::new(SharedColorExtraction),
        Arc::new(SharedShapeExtraction),
    )
}

fn recording_controller_with(
    manager: SchemeManager,
    extraction: Arc<dyn ColorExtraction>,
) -> RecordingController {
    recording_controller_with_shape(manager, extraction, Arc::new(SharedShapeExtraction))
}

fn recording_controller_with_shape(
    manager: SchemeManager,
    extraction: Arc<dyn ColorExtraction>,
    shape_extraction: Arc<dyn ShapeExtraction>,
) -> RecordingController {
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
        manager,
        store_reader,
        inspection.clone(),
        extraction,
        shape_extraction,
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
        vec![],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }),
    )
}

fn completed_with_identity(
    metadata: crate::inspection::message::InspectionMetadata,
    frame: Arc<Frame>,
    stage_id: &str,
    display_name: &str,
) -> InspectionPresentation {
    InspectionPresentation::new(
        metadata,
        frame,
        vec![PresentationStageIdentity::new(
            crate::domain::id::StageId::new(stage_id).unwrap(),
            display_name.into(),
        )],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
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
        vec![],
        InspectionPresentationOutcome::Failed(InspectionError::DecisionEvaluationFailed {
            decision_rule_kind: DecisionRuleKind::AlwaysPass,
            code: "failed".into(),
            diagnostic: "failed".into(),
        }),
    )
}

mod color_extraction;
mod commands;
mod enter_edit;
mod enter_production;
mod events;
mod inspection;
mod return_home;
mod scheme_wait;
mod shape_extraction;
mod shutdown;
mod startup;
mod test_inspection;
mod validate_draft;
