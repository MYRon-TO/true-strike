use super::*;

struct TestAuthoringService {
    formal: Arc<dyn AuthoringService>,
    color: Arc<dyn ColorExtraction>,
    shape: Arc<dyn ShapeExtraction>,
}
impl TestAuthoringService {
    fn new(
        formal: Arc<dyn AuthoringService>,
        color: Arc<dyn ColorExtraction>,
        shape: Arc<dyn ShapeExtraction>,
    ) -> Self {
        Self {
            formal,
            color,
            shape,
        }
    }
}
impl AuthoringService for TestAuthoringService {
    fn prepare_color(
        &self,
        config: &InspectionSchemeConfig,
        source: &ColorExtractionSource,
    ) -> Result<PreparedColorAuthoring, crate::application::authoring::AuthoringPreparationFailure>
    {
        self.formal.prepare_color(config, source)
    }
    fn extract_color(
        &self,
        context: AuthoringContext,
        prepared: PreparedColorAuthoring,
    ) -> crate::application::authoring::ColorAuthoringResult {
        match self.color.measure(&context.frame, prepared.roi) {
            ColorMeasurementOutcome::Completed(v) => {
                Ok(crate::application::authoring::ColorTargetCandidate::new(
                    crate::application::authoring::AuthoringToken::new(
                        context.mode_session_id,
                        context.draft_version,
                        context.frame.frame_id(),
                        crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
                        Some(prepared.stage_id),
                    ),
                    prepared.roi,
                    context.frame,
                    v.mean_r,
                    v.mean_g,
                    v.mean_b,
                    v.mean_h_deg,
                    v.mean_s,
                    v.mean_v,
                    v.pixel_count,
                ))
            }
            ColorMeasurementOutcome::Failed(e) => {
                Err(crate::adapters::authoring::map_color_failure(e))
            }
            ColorMeasurementOutcome::Cancelled => {
                panic!("uncancellable color extraction was cancelled")
            }
        }
    }
    fn prepare_shape(
        &self,
        config: &InspectionSchemeConfig,
        source: &ShapeExtractionSource,
    ) -> Result<PreparedShapeAuthoring, crate::application::authoring::AuthoringPreparationFailure>
    {
        self.formal.prepare_shape(config, source)
    }
    fn extract_shape(
        &self,
        context: AuthoringContext,
        prepared: PreparedShapeAuthoring,
    ) -> crate::application::authoring::ShapeAuthoringResult {
        let thresholds = crate::shape::preprocess::EdgeThresholds {
            low: prepared.preprocessing.low_threshold,
            high: prepared.preprocessing.high_threshold,
        };
        crate::adapters::authoring::map_shape(
            self.shape.extract(&context.frame, prepared.roi, thresholds),
            context,
            prepared,
        )
    }
}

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
    camera::fake::{
        FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakePixelFormat, FakeReceipt,
        FakeSourceImage, MultiDeviceFakeFactory,
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionId, SchemeId},
        time::{SystemUtcClock, UtcTimestamp},
    },
    frame_store::{LatestFrameWriter, latest_frame_store_with_shutdown},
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

struct TestCameraRuntime {
    completion: JoinHandle<()>,
}

fn test_camera_runtime() -> TestCameraRuntime {
    TestCameraRuntime {
        completion: tokio::spawn(std::future::pending()),
    }
}

fn terminal_camera_image() -> FakeSourceImage {
    FakeSourceImage {
        width: 1,
        height: 1,
        stride: 3,
        format: FakePixelFormat::Rgb8,
        bytes: vec![0, 0, 0],
    }
}

fn reusable_camera_factory(barrier: &FakeBarrier) -> MultiDeviceFakeFactory {
    let (factory, _receipts) = MultiDeviceFakeFactory::new([("camera-0", "Fake camera")]);
    for _ in 0..8 {
        factory.push_script(
            "camera-0",
            [
                FakeCaptureStep::Block(barrier.clone()),
                FakeCaptureStep::Image(terminal_camera_image()),
            ],
        );
    }
    factory
}

async fn return_home_after_camera_stop_boundary(
    app: &mut AppController,
    capture: &FakeBarrier,
) -> ReturnHomeResponse {
    let client = app.client.clone();
    let response = tokio::spawn(async move { client.return_home().await });
    app.snapshots
        .wait_for(|snapshot| {
            snapshot.camera_status == crate::app_controller::snapshot::CameraStatus::Stopping
        })
        .await
        .expect("snapshot sender closed before active camera reached Stopping");
    capture.release();
    response.await.expect("ReturnHome task panicked")
}

fn controller() -> (
    AppController,
    TestCameraRuntime,
    FakeBarrier,
    watch::Sender<InspectionActorProjection>,
    mpsc::UnboundedSender<InspectionEvent>,
) {
    controller_with_manager(SchemeManager::from_registry(Arc::new(
        OperatorRegistry::formal(crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD),
    )))
}

fn controller_with_manager(
    scheme_manager: SchemeManager,
) -> (
    AppController,
    TestCameraRuntime,
    FakeBarrier,
    watch::Sender<InspectionActorProjection>,
    mpsc::UnboundedSender<InspectionEvent>,
) {
    let barrier = FakeBarrier::new();
    let factory = reusable_camera_factory(&barrier);
    let (writer, reader, store) = latest_frame_store_with_shutdown();
    let camera_dependencies = CameraSessionDependencies::new(
        Arc::new(factory),
        writer,
        store,
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let controller = spawn_app_controller_with_commands(
        camera_dependencies,
        scheme_manager,
        reader,
        Arc::new(TestInspection),
        Arc::new(TestAuthoringService::new(
            Arc::new(crate::adapters::authoring::BuiltinAuthoringAdapter),
            Arc::new(SharedColorExtraction),
            Arc::new(SharedShapeExtraction),
        )),
        Arc::new(crate::adapters::presentation::builtin_registry()),
        projection_rx,
        events_rx,
        None,
    );
    (
        controller,
        test_camera_runtime(),
        barrier,
        projection_tx,
        events_tx,
    )
}

type RecordingController = (
    AppController,
    TestCameraRuntime,
    FakeBarrier,
    LatestFrameWriter,
    Arc<RecordingInspection>,
    watch::Sender<InspectionActorProjection>,
    mpsc::UnboundedSender<InspectionEvent>,
);

fn recording_controller() -> RecordingController {
    recording_controller_with_shape(
        SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        ))),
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
    recording_controller_with_shape_and_factory(manager, extraction, shape_extraction).0
}

fn recording_controller_with_shared_factory() -> (RecordingController, Arc<MultiDeviceFakeFactory>)
{
    recording_controller_with_shape_and_factory(
        SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        ))),
        Arc::new(SharedColorExtraction),
        Arc::new(SharedShapeExtraction),
    )
}

fn recording_controller_with_shape_and_factory(
    manager: SchemeManager,
    extraction: Arc<dyn ColorExtraction>,
    shape_extraction: Arc<dyn ShapeExtraction>,
) -> (RecordingController, Arc<MultiDeviceFakeFactory>) {
    let barrier = FakeBarrier::new();
    let factory = Arc::new(reusable_camera_factory(&barrier));
    let (store_writer, store_reader, store) = latest_frame_store_with_shutdown();
    let camera_dependencies = CameraSessionDependencies::new(
        factory.clone(),
        store_writer.clone(),
        store,
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let inspection = Arc::new(RecordingInspection::default());
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let controller = spawn_app_controller_with_commands(
        camera_dependencies,
        manager,
        store_reader,
        inspection.clone(),
        Arc::new(TestAuthoringService::new(
            Arc::new(crate::adapters::authoring::BuiltinAuthoringAdapter),
            extraction,
            shape_extraction,
        )),
        Arc::new(crate::adapters::presentation::builtin_registry()),
        projection_rx,
        events_rx,
        None,
    );
    (
        (
            controller,
            test_camera_runtime(),
            barrier,
            store_writer,
            inspection,
            projection_tx,
            events_tx,
        ),
        factory,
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
mod wu2_a;
