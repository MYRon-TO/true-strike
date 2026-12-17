//! Public inspection protocol and pinned-input integration checks.

use std::sync::Arc;

use true_strike_domain::{
    frame::{Frame, Rgb8Image},
    id::{ChannelId, FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
    time::UtcTimestamp,
};
use true_strike_inspection::runtime::message::{
    CancellationReason, InspectionActorProjection, InspectionEvent, InspectionKind,
    InspectionMetadata, InspectionScope,
};

fn metadata(frame: &Frame) -> InspectionMetadata {
    InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        ModeSessionIdGenerator::new().next(),
        InspectionKind::Test,
        InspectionScope::Workpiece,
        [(ChannelId::new("left").unwrap(), frame.frame_id())].into(),
        SchemeId::new("actor_integration_test").unwrap(),
        1,
        UtcTimestamp::new(2, 0).unwrap(),
    )
}

#[test]
fn projections_and_timeout_events_do_not_extend_frame_lifetime() {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let weak_frame = Arc::downgrade(&frame);
    let metadata = metadata(&frame);
    let projection =
        InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout);
    let timeout = InspectionEvent::InspectionTimedOut { metadata };

    drop(frame);
    assert!(weak_frame.upgrade().is_none());
    assert!(matches!(
        projection,
        InspectionActorProjection::Cancelling(_, CancellationReason::Timeout)
    ));
    assert!(matches!(
        timeout,
        InspectionEvent::InspectionTimedOut { .. }
    ));
}

#[path = "common/shape.rs"]
mod shape;

use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};
use true_strike_domain::{
    frame::FrameSet,
    id::StageId,
    time::{ManualTimeDriver, SystemUtcClock},
};
use true_strike_inspection::{
    config::{DecisionRule, ParameterValue},
    descriptor::OperatorRegistry,
    operators::shape_template_match,
    plan::{InspectionTaskPlan, build_inspection_plan},
    runtime::{
        actor,
        message::{SubmitInspection, SubmitInspectionResponse},
        operator::{ExecutableOperator, OperatorExecutionContext, OperatorOutcome},
        presentation::InspectionPresentationOutcome,
        result::{StageOutputValue, Visualization, VisualizationGeometry, VisualizationSemantic},
    },
};

struct GatedShape(Arc<dyn ExecutableOperator>);
struct Gate {
    entered: tokio::sync::oneshot::Sender<()>,
    release: mpsc::Receiver<()>,
}
static FIRST_STAGE: Mutex<Option<Gate>> = Mutex::new(None);

impl ExecutableOperator for GatedShape {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        let gate = FIRST_STAGE.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.entered.send(()).unwrap();
            gate.release.recv().unwrap();
        }
        self.0.execute(context)
    }
}

fn gated_shape(parameters: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    Arc::new(GatedShape((shape_template_match::descriptor()
        .build_contract
        .builder)(parameters)))
}

#[tokio::test]
async fn preview_replacement_cannot_retarget_pinned_outputs_or_primitives() {
    let mut config = shape::shape_config(DecisionRule::AlwaysPass);
    let source = config.channels.pop().unwrap();
    let ids = FrameIdGenerator::new();
    let mut frames = vec![];
    for name in ["right", "left"] {
        let mut channel = source.clone();
        channel.channel_id = ChannelId::new(name).unwrap();
        channel.stages[0].stage_id = StageId::new(format!("{name}_shape")).unwrap();
        config.channels.push(channel);
    }
    for blank_left in [false, true] {
        frames.push(
            FrameSet::new(config.channels.iter().map(|channel| {
                let blank = (channel.channel_id.as_str() == "left") == blank_left;
                (
                    channel.channel_id.clone(),
                    Arc::new(shape::shape_frame_with_ids(1280, 720, blank, &ids)),
                )
            }))
            .unwrap(),
        );
    }
    let mut descriptor = shape_template_match::descriptor();
    descriptor.build_contract.builder = gated_shape;
    let grace = Duration::from_secs(10);
    let registry = OperatorRegistry::new(vec![descriptor], grace);
    let plan = Arc::new(build_inspection_plan(&config, &registry).unwrap());
    let time = Arc::new(ManualTimeDriver::new());
    let (mut handle, worker) = actor::spawn(
        Arc::new(SystemUtcClock),
        time.clone(),
        time,
        Duration::from_secs(30),
        grace,
    );
    let session = ModeSessionIdGenerator::new().next();
    let (entered, started) = tokio::sync::oneshot::channel();
    let (release, wait) = mpsc::channel();
    *FIRST_STAGE.lock().unwrap() = Some(Gate {
        entered,
        release: wait,
    });
    let mut gate = Some((started, release));
    let mut preview = frames[0].clone();
    for expected in &frames {
        let request = SubmitInspection {
            mode_session_id: session,
            inspection_kind: InspectionKind::Production,
            scope: InspectionScope::Workpiece,
            frame_set: preview.clone(),
            plan: InspectionTaskPlan::Workpiece(plan.clone()),
        };
        let SubmitInspectionResponse::Accepted(metadata) = handle.client.submit(request).await
        else {
            panic!("expected accepted workpiece")
        };
        assert_eq!(metadata.frame_ids(), &expected.frame_ids());
        if let Some((started, release)) = gate.take() {
            started.await.unwrap();
            preview = frames[1].clone();
            config.channels.clear();
            release.send(()).unwrap();
        }
        let InspectionEvent::InspectionCompleted { presentation } =
            handle.events.recv().await.unwrap()
        else {
            panic!("expected completion")
        };
        assert_eq!(presentation.metadata(), &metadata);
        assert_eq!(presentation.frame_set(), expected);
        let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
            panic!("expected complete output")
        };
        assert_pinned_shapes(output, expected);
    }
    handle.client.close().await;
    worker.close().await.unwrap();
    handle.wait().await;
}

fn assert_pinned_shapes(
    output: &true_strike_inspection::runtime::result::InspectionCoreOutput,
    expected: &FrameSet,
) {
    assert_eq!(output.channels.len(), 2);
    for channel in &output.channels {
        let frame = expected.get(&channel.channel_id).unwrap();
        let matched = frame.image().pixel(500, 300) == Some([255; 3]);
        let stage = &channel.stage_outputs[0];
        assert_eq!(
            stage.stage_id.as_str(),
            format!("{}_shape", channel.channel_id.as_str())
        );
        assert_eq!(
            stage
                .output
                .fields
                .iter()
                .find(|f| f.field_id.as_str() == "matched")
                .unwrap()
                .value,
            StageOutputValue::Bool(matched)
        );
        let Visualization::Primitives(primitives) = &channel.visualization else {
            panic!("expected shape primitives")
        };
        assert!(
            primitives
                .iter()
                .all(|p| p.source_stage_id == stage.stage_id)
        );
        let missing = primitives
            .iter()
            .find(|p| p.semantic == VisualizationSemantic::MissingTemplate)
            .unwrap();
        let VisualizationGeometry::PixelPointSet(points) = &missing.geometry else {
            panic!("expected missing template points")
        };
        assert_eq!(points.points().is_empty(), matched);
    }
}
