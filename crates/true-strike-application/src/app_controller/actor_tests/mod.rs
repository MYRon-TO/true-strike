use super::*;

struct TestAuthoringService {
    color: Arc<dyn ColorExtraction>,
    shape: Arc<dyn ShapeExtraction>,
}

impl TestAuthoringService {
    fn new(color: Arc<dyn ColorExtraction>, shape: Arc<dyn ShapeExtraction>) -> Self {
        Self { color, shape }
    }
}

impl AuthoringService for TestAuthoringService {
    fn prepare_color(
        &self,
        config: &InspectionSchemeConfig,
        source: &ColorExtractionSource,
    ) -> Result<PreparedColorAuthoring, crate::application::authoring::AuthoringPreparationFailure>
    {
        use crate::application::authoring::AuthoringPreparationFailure;
        let expected_operator_id = crate::domain::id::OperatorId::new("color_mean_match").unwrap();
        let (stage_id, existing_stage_id, roi) = match source {
            ColorExtractionSource::NewStage { stage_id, roi, .. } => (stage_id.clone(), None, *roi),
            ColorExtractionSource::ExistingStage { stage_id } => {
                let stage = config
                    .channels
                    .iter()
                    .flat_map(|c| &c.stages)
                    .find(|stage| stage.stage_id == *stage_id)
                    .unwrap();
                if stage.operator_id != expected_operator_id {
                    return Err(AuthoringPreparationFailure::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    });
                }
                let roi = crate::scheme::NormalizedRoi {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                };
                (stage_id.clone(), Some(stage_id.clone()), roi)
            }
        };
        Ok(PreparedColorAuthoring {
            stage_id,
            existing_stage_id,
            expected_operator_id,
            roi,
        })
    }

    fn extract_color(
        &self,
        context: AuthoringContext,
        prepared: PreparedColorAuthoring,
    ) -> crate::application::authoring::ColorAuthoringResult {
        use crate::application::authoring::{
            AuthoringToken, ColorExtractionFailure, ColorTargetCandidate,
        };
        match self.color.measure(&context.frame, prepared.roi) {
            ColorMeasurementOutcome::Completed(value) => Ok(ColorTargetCandidate::new(
                AuthoringToken::new(
                    context.mode_session_id,
                    context.draft_version,
                    context.channel_id,
                    context.frame.frame_id(),
                    prepared.expected_operator_id,
                    Some(prepared.stage_id),
                ),
                prepared.roi,
                context.frame,
                value.mean_r,
                value.mean_g,
                value.mean_b,
                value.mean_h_deg,
                value.mean_s,
                value.mean_v,
                value.pixel_count,
            )),
            ColorMeasurementOutcome::Failed(error) => Err(match error {
                crate::scheme::operators::color_measurement::ColorMeasurementError::InvalidRoiEdge => ColorExtractionFailure::InvalidRoiEdge,
                crate::scheme::operators::color_measurement::ColorMeasurementError::RoiEdgeOutOfBounds => ColorExtractionFailure::RoiEdgeOutOfBounds,
                crate::scheme::operators::color_measurement::ColorMeasurementError::EmptyRasterizedRoi => ColorExtractionFailure::EmptyRasterizedRoi,
                crate::scheme::operators::color_measurement::ColorMeasurementError::ArithmeticOverflow => ColorExtractionFailure::ArithmeticOverflow,
                crate::scheme::operators::color_measurement::ColorMeasurementError::CoordinateOutOfBounds => ColorExtractionFailure::CoordinateOutOfBounds,
                crate::scheme::operators::color_measurement::ColorMeasurementError::PixelCountExceedsI64 => ColorExtractionFailure::PixelCountExceedsI64,
                crate::scheme::operators::color_measurement::ColorMeasurementError::NonFiniteResult => ColorExtractionFailure::NonFiniteResult,
            }),
            ColorMeasurementOutcome::Cancelled => panic!("scripted color authoring cancellation"),
        }
    }

    fn prepare_shape(
        &self,
        config: &InspectionSchemeConfig,
        source: &ShapeExtractionSource,
    ) -> Result<PreparedShapeAuthoring, crate::application::authoring::AuthoringPreparationFailure>
    {
        use crate::application::authoring::AuthoringPreparationFailure;
        let expected_operator_id =
            crate::domain::id::OperatorId::new("shape_template_match").unwrap();
        let (source_stage_id, roi, preprocessing) = match source {
            ShapeExtractionSource::NewStage {
                search_roi,
                preprocessing,
                ..
            } => (None, *search_roi, *preprocessing),
            ShapeExtractionSource::ExistingStage {
                stage_id,
                search_roi,
                preprocessing,
            } => {
                let stage = config
                    .channels
                    .iter()
                    .flat_map(|c| &c.stages)
                    .find(|stage| stage.stage_id == *stage_id)
                    .unwrap();
                if stage.operator_id != expected_operator_id {
                    return Err(AuthoringPreparationFailure::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    });
                }
                (Some(stage_id.clone()), *search_roi, *preprocessing)
            }
        };
        let thresholds = crate::shape::preprocess::EdgeThresholds {
            low: preprocessing.low_threshold,
            high: preprocessing.high_threshold,
        };
        match crate::shape::preprocess::validate_extraction_inputs(roi, thresholds) {
            Ok(()) => Ok(PreparedShapeAuthoring {
                source_stage_id,
                expected_operator_id,
                roi,
                preprocessing,
            }),
            Err(crate::shape::preprocess::ExtractionError::InvalidRoiEdge) => {
                Err(AuthoringPreparationFailure::InvalidRoi)
            }
            Err(crate::shape::preprocess::ExtractionError::InvalidThresholds) => {
                Err(AuthoringPreparationFailure::InvalidThresholds)
            }
            Err(error) => panic!("unexpected scripted preparation error: {error:?}"),
        }
    }

    fn extract_shape(
        &self,
        context: AuthoringContext,
        prepared: PreparedShapeAuthoring,
    ) -> crate::application::authoring::ShapeAuthoringResult {
        use crate::application::authoring::{
            AuthoringToken, PixelBounds, PixelPoint, ShapeCandidatePreview, ShapeExtractionFailure,
            ShapeTemplateCandidate,
        };
        let thresholds = crate::shape::preprocess::EdgeThresholds {
            low: prepared.preprocessing.low_threshold,
            high: prepared.preprocessing.high_threshold,
        };
        match self.shape.extract(&context.frame, prepared.roi, thresholds) {
            crate::shape::preprocess::ExtractionOutcome::Completed(extraction) => {
                Ok(ShapeTemplateCandidate::new(
                    AuthoringToken::new(
                        context.mode_session_id,
                        context.draft_version,
                        context.channel_id,
                        context.frame.frame_id(),
                        prepared.expected_operator_id,
                        prepared.source_stage_id,
                    ),
                    prepared.roi,
                    prepared.preprocessing,
                    ShapeCandidatePreview {
                        canonical_width: u32::from(extraction.template.canonical_width()),
                        canonical_height: u32::from(extraction.template.canonical_height()),
                        edge_points: extraction
                            .template
                            .edge_points()
                            .iter()
                            .map(|p| PixelPoint {
                                x: u32::from(p.x),
                                y: u32::from(p.y),
                            })
                            .collect(),
                        bounds: PixelBounds {
                            min_x: u32::from(extraction.template_bounds.min_x),
                            min_y: u32::from(extraction.template_bounds.min_y),
                            max_x: u32::from(extraction.template_bounds.max_x),
                            max_y: u32::from(extraction.template_bounds.max_y),
                        },
                        edge_count: extraction.edge_count,
                        edge_density: extraction.edge_density,
                        raw_edge_count: extraction.raw_edge_count,
                        border_filtered_edge_count: extraction.border_filtered_edge_count,
                        border_filtered_edge_ratio: extraction.border_filtered_edge_ratio,
                    },
                    context.frame,
                    extraction.template,
                ))
            }
            crate::shape::preprocess::ExtractionOutcome::Cancelled => {
                panic!("scripted shape authoring cancellation")
            }
            crate::shape::preprocess::ExtractionOutcome::Failed(error) => Err(match error {
                crate::shape::preprocess::ExtractionError::InvalidThresholds => {
                    ShapeExtractionFailure::InvalidThresholds
                }
                crate::shape::preprocess::ExtractionError::InvalidRoiEdge => {
                    ShapeExtractionFailure::InvalidRoiEdge
                }
                crate::shape::preprocess::ExtractionError::RoiEdgeOutOfBounds => {
                    ShapeExtractionFailure::RoiEdgeOutOfBounds
                }
                crate::shape::preprocess::ExtractionError::EmptyRasterizedRoi => {
                    ShapeExtractionFailure::EmptyRasterizedRoi
                }
                crate::shape::preprocess::ExtractionError::DimensionsExceeded => {
                    ShapeExtractionFailure::DimensionsExceeded
                }
                crate::shape::preprocess::ExtractionError::ArithmeticOverflow => {
                    ShapeExtractionFailure::ArithmeticOverflow
                }
                crate::shape::preprocess::ExtractionError::CoordinateOutOfBounds => {
                    ShapeExtractionFailure::CoordinateOutOfBounds
                }
                crate::shape::preprocess::ExtractionError::NoEdges => {
                    ShapeExtractionFailure::NoEdges
                }
                crate::shape::preprocess::ExtractionError::TooFewEdges => {
                    ShapeExtractionFailure::TooFewEdges
                }
                crate::shape::preprocess::ExtractionError::TooManyEdges => {
                    ShapeExtractionFailure::TooManyEdges
                }
                crate::shape::preprocess::ExtractionError::Template(error) => match error {
                    crate::shape::template::TemplateError::InvalidWidth => {
                        ShapeExtractionFailure::TemplateInvalidWidth
                    }
                    crate::shape::template::TemplateError::InvalidHeight => {
                        ShapeExtractionFailure::TemplateInvalidHeight
                    }
                    crate::shape::template::TemplateError::PixelCountExceeded => {
                        ShapeExtractionFailure::TemplatePixelCountExceeded
                    }
                    crate::shape::template::TemplateError::TooFewEdgePoints => {
                        ShapeExtractionFailure::TemplateTooFewEdgePoints
                    }
                    crate::shape::template::TemplateError::TooManyEdgePoints => {
                        ShapeExtractionFailure::TemplateTooManyEdgePoints
                    }
                    crate::shape::template::TemplateError::PointOutOfBounds => {
                        ShapeExtractionFailure::TemplatePointOutOfBounds
                    }
                    crate::shape::template::TemplateError::PointsNotStrictlyOrdered => {
                        ShapeExtractionFailure::TemplatePointsNotStrictlyOrdered
                    }
                    crate::shape::template::TemplateError::IntegrityMismatch => {
                        ShapeExtractionFailure::TemplateIntegrityMismatch
                    }
                },
            }),
        }
    }
}

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

struct TestColorEditor;

impl crate::application::editing::OperatorEditingAdapter for TestColorEditor {
    fn project(
        &self,
        _stage: &crate::scheme::StageConfig,
    ) -> crate::application::editing::EditorValues {
        crate::application::editing::EditorValues::Unsupported
    }

    fn mutation(
        &self,
        config: &InspectionSchemeConfig,
        request: &crate::application::editing::EditRequest,
        candidate: Option<&crate::application::editing::AuthoringCandidate>,
    ) -> Result<DraftMutation, &'static str> {
        use crate::application::editing::{AuthoringCandidate, EditRequest};
        match request {
            EditRequest::ConfirmColor { token, channel_id } => {
                let Some(AuthoringCandidate::Color(candidate)) = candidate else {
                    return Err("color candidate missing");
                };
                let stage_id = token.stage_id().ok_or("stage missing")?;
                let stage = config
                    .channels
                    .iter()
                    .filter(|c| &c.channel_id == channel_id)
                    .flat_map(|c| &c.stages)
                    .find(|stage| {
                        &stage.stage_id == stage_id && &stage.operator_id == token.operator_id()
                    })
                    .ok_or("operator mismatch")?;
                let mut parameters = stage.parameters.clone();
                let crate::scheme::ParameterValue::Object(fields) = &mut parameters else {
                    return Err("invalid color parameters");
                };
                let target = fields
                    .iter_mut()
                    .find(|(name, _)| name == "target")
                    .ok_or("target missing")?;
                target.1 = color_target_parameters(
                    candidate.target_h_deg,
                    candidate.target_s,
                    candidate.target_v,
                )?;
                Ok(DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters,
                })
            }
            EditRequest::InsertColor {
                channel_id,
                operator_id,
                stage_id,
                display_name,
                before_stage_id,
                values,
            } => Ok(DraftMutation::InsertStage {
                channel_id: channel_id.clone(),
                before_stage_id: before_stage_id.clone(),
                stage: crate::scheme::StageConfig {
                    stage_id: stage_id.clone(),
                    display_name: display_name.clone(),
                    operator_id: operator_id.clone(),
                    enabled: true,
                    parameters: color_parameters(values)?,
                },
            }),
            _ => Err("unsupported test color edit"),
        }
    }
}

fn finite(value: f64) -> Result<crate::scheme::ParameterValue, &'static str> {
    crate::scheme::FiniteF64::new(value)
        .map(crate::scheme::ParameterValue::Float64)
        .ok_or("non-finite test color value")
}

fn color_target_parameters(
    h: f64,
    s: f64,
    v: f64,
) -> Result<crate::scheme::ParameterValue, &'static str> {
    Ok(crate::scheme::ParameterValue::Object(vec![
        ("h_deg".into(), finite(h)?),
        ("s".into(), finite(s)?),
        ("v".into(), finite(v)?),
    ]))
}

fn color_parameters(
    values: &crate::application::editing::ColorEditorValues,
) -> Result<crate::scheme::ParameterValue, &'static str> {
    Ok(crate::scheme::ParameterValue::Object(vec![
        (
            "roi".into(),
            crate::scheme::ParameterValue::Object(vec![
                ("x".into(), finite(values.roi.x)?),
                ("y".into(), finite(values.roi.y)?),
                ("width".into(), finite(values.roi.width)?),
                ("height".into(), finite(values.roi.height)?),
            ]),
        ),
        (
            "target".into(),
            color_target_parameters(values.target_h_deg, values.target_s, values.target_v)?,
        ),
        (
            "tolerance".into(),
            color_target_parameters(
                values.tolerance_h_deg,
                values.tolerance_s,
                values.tolerance_v,
            )?,
        ),
    ]))
}

fn test_presentation_registry() -> crate::application::presentation::OperatorPresentationRegistry {
    crate::application::presentation::OperatorPresentationRegistry::default().with_editors([(
        crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
        Arc::new(TestColorEditor) as Arc<dyn crate::application::editing::OperatorEditingAdapter>,
    )])
}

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
    submit_probe: Mutex<Option<Box<dyn FnOnce() + Send>>>,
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
        if let Some(probe) = self.submit_probe.lock().unwrap().take() {
            probe();
        }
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
        FakeBarrier, FakeCaptureStep, FakePixelFormat, FakeSourceImage, MultiDeviceFakeFactory,
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionId, SchemeId},
        time::{SystemUtcClock, UtcTimestamp},
    },
    frame_store::TestChannelWriter,
    inspection::{
        presentation::{
            InspectionPresentation, InspectionPresentationOutcome, PresentationStageIdentity,
        },
        result::{
            ChannelOutput, DecisionRuleKind, InspectionCoreOutput, InspectionDecision,
            InspectionError, ScopeResult, Visualization,
        },
    },
    scheme::OperatorRegistry,
};

pub(super) const VALID_EMPTY: &[u8] = br#"{
        "format_version": 3,
        "scheme_id": "empty_production",
        "revision": 1,
        "name": "Empty production",
        "channels":[{"channel_id":"main","display_name":"Main","stages": []}],
        "decision_rule": {"kind": "always_pass"}
    }"#;

fn main_channel() -> ChannelId {
    ChannelId::new("main").unwrap()
}

fn main_bindings() -> Vec<CameraBinding> {
    vec![CameraBinding {
        channel_id: main_channel(),
        device_id: "camera-0".into(),
    }]
}

fn online(bindings: Vec<CameraBinding>) -> Vec<ChannelAssignment> {
    bindings.into_iter().map(Into::into).collect()
}

impl AppControllerClient {
    async fn pair(&self, source: PairingSource) -> PairingId {
        match self.begin_pairing(source).await {
            BeginPairingResponse::PairingStarted { pairing_id, .. } => pairing_id,
            error => panic!("pairing failed: {error:?}"),
        }
    }
    async fn pair_production(
        &self,
        path: PathBuf,
        bindings: Vec<CameraBinding>,
    ) -> EnterProductionModeResponse {
        let id = self.pair(PairingSource::Production(path.clone())).await;
        self.enter_production_mode(path, id, online(bindings)).await
    }
    async fn pair_edit(
        &self,
        session: ModeSessionId,
        version: u64,
        bindings: Vec<CameraBinding>,
        offline: &[&str],
    ) -> ApplyEditBindingsResponse {
        let id = self.pair(PairingSource::Edit(session)).await;
        let mut assignments = online(bindings);
        assignments.extend(offline.iter().map(|id| ChannelAssignment {
            channel_id: ChannelId::new(*id).unwrap(),
            device_id: None,
        }));
        self.apply_edit_bindings(id, version, assignments).await
    }
}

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
            matches!(
                snapshot.camera_status.get(&main_channel()).map(|s| s.actor),
                Some(CameraActorProjection::Stopping(_))
            )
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
    let store = ChannelFrameStore::default();
    let camera_dependencies = CameraSessionDependencies::new(
        Arc::new(factory),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let controller = spawn_app_controller_with_commands(
        camera_dependencies,
        scheme_manager,
        store,
        Arc::new(TestInspection),
        Arc::new(TestAuthoringService::new(
            Arc::new(SharedColorExtraction),
            Arc::new(SharedShapeExtraction),
        )),
        Arc::new(test_presentation_registry()),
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
    TestChannelWriter,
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
    let store = ChannelFrameStore::default();
    let store_writer = store.test_writer(main_channel());
    let camera_dependencies = CameraSessionDependencies::new(
        factory.clone(),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let inspection = Arc::new(RecordingInspection::default());
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let controller = spawn_app_controller_with_commands(
        camera_dependencies,
        manager,
        store,
        inspection.clone(),
        Arc::new(TestAuthoringService::new(extraction, shape_extraction)),
        Arc::new(test_presentation_registry()),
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

pub(super) fn frame(pixel: u8) -> Arc<Frame> {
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
    metadata_for(
        session,
        frame,
        InspectionIdGenerator::new().next(),
        InspectionKind::Production,
    )
}

fn metadata_for(
    session: ModeSessionId,
    frame: &Frame,
    id: crate::domain::id::InspectionId,
    kind: InspectionKind,
) -> crate::inspection::message::InspectionMetadata {
    crate::inspection::message::InspectionMetadata::new(
        id,
        session,
        kind,
        InspectionScope::Workpiece,
        [(main_channel(), frame.frame_id())].into(),
        SchemeId::new("empty_production").unwrap(),
        1,
        UtcTimestamp::new(2, 0).unwrap(),
    )
}

async fn accept_before_extraction(
    app: &AppController,
    writer: &TestChannelWriter,
    inspection: &RecordingInspection,
    session: ModeSessionId,
    frame: Arc<Frame>,
) -> InspectionPresentation {
    let accepted = metadata_for(
        session,
        &frame,
        InspectionIdGenerator::new().next(),
        InspectionKind::Test,
    );
    writer.publish(frame.clone());
    inspection.respond_with(SubmitInspectionResponse::Accepted(accepted.clone()));
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(accepted.clone())
    );
    completed(accepted, frame)
}

fn completed_outcome() -> InspectionPresentationOutcome {
    InspectionPresentationOutcome::Completed(InspectionCoreOutput {
        scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
        channels: vec![ChannelOutput {
            channel_id: main_channel(),
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }],
    })
}

fn completed(
    metadata: crate::inspection::message::InspectionMetadata,
    frame: Arc<Frame>,
) -> InspectionPresentation {
    InspectionPresentation::new(
        metadata,
        crate::domain::frame::FrameSet::new([(main_channel(), frame)]).unwrap(),
        vec![],
        completed_outcome(),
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
        crate::domain::frame::FrameSet::new([(main_channel(), frame)]).unwrap(),
        vec![PresentationStageIdentity::new(
            main_channel(),
            crate::domain::id::StageId::new(stage_id).unwrap(),
            display_name.into(),
        )],
        completed_outcome(),
    )
}

fn failed(
    metadata: crate::inspection::message::InspectionMetadata,
    frame: Arc<Frame>,
) -> InspectionPresentation {
    InspectionPresentation::new(
        metadata,
        crate::domain::frame::FrameSet::new([(main_channel(), frame)]).unwrap(),
        vec![],
        InspectionPresentationOutcome::Failed(InspectionError::DecisionEvaluationFailed {
            decision_rule_kind: DecisionRuleKind::AlwaysPass,
            code: "failed".into(),
            diagnostic: "failed".into(),
        }),
    )
}

mod channel_sessions;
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
