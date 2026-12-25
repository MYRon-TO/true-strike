use super::*;
use crate::{
    domain::{
        frame::{FrameSet, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    },
    inspection::{
        message::InspectionMetadata,
        presentation::PresentationStageIdentity,
        result::{
            ChannelOutput, DecisionRuleKind, Defect, InspectionCoreOutput, InspectionError,
            ScopeResult, Visualization,
        },
    },
};
use result_views::{ResultTone, result_tone};

fn id(name: &str) -> ChannelId {
    ChannelId::new(name).unwrap()
}
fn frame(ids: &FrameIdGenerator, width: u32) -> Arc<Frame> {
    Arc::new(Frame::new(
        ids.next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, 1, vec![0; width as usize * 3]).unwrap(),
    ))
}
fn output(channel: &str) -> ChannelOutput {
    ChannelOutput {
        channel_id: id(channel),
        stage_outputs: vec![],
        measurements: vec![],
        defects: vec![],
        visualization: Visualization::None,
    }
}
fn completed(scope_result: ScopeResult) -> InspectionPresentationOutcome {
    InspectionPresentationOutcome::Completed(InspectionCoreOutput {
        scope_result,
        channels: vec![output("main")],
    })
}
fn single(outcome: InspectionPresentationOutcome) -> InspectionPresentation {
    let scope = if matches!(&outcome,InspectionPresentationOutcome::Completed(output) if output.scope_result==ScopeResult::ChannelTest)
    {
        InspectionScope::Channel(id("main"))
    } else {
        InspectionScope::Workpiece
    };
    let frames = FrameSet::new([(id("main"), frame(&FrameIdGenerator::new(), 1))]).unwrap();
    presentation(frames, scope, vec![], outcome)
}
fn presentation(
    frames: FrameSet,
    scope: InspectionScope,
    stages: Vec<PresentationStageIdentity>,
    outcome: InspectionPresentationOutcome,
) -> InspectionPresentation {
    InspectionPresentation::new(
        InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Test,
            scope,
            frames.frame_ids(),
            SchemeId::new("scheme").unwrap(),
            1,
            UtcTimestamp::new(1, 0).unwrap(),
        ),
        frames,
        stages,
        outcome,
    )
}

#[test]
fn result_display_distinguishes_pass_fail_and_execution_failure() {
    for (scope, tone) in [
        (
            ScopeResult::Workpiece(InspectionDecision::Pass),
            ResultTone::Pass,
        ),
        (
            ScopeResult::Workpiece(InspectionDecision::Fail),
            ResultTone::Fail,
        ),
        (ScopeResult::ChannelTest, ResultTone::Local),
    ] {
        assert_eq!(result_tone(&single(completed(scope))), tone);
    }
    let failed = single(InspectionPresentationOutcome::Failed(
        InspectionError::DecisionEvaluationFailed {
            decision_rule_kind: DecisionRuleKind::Expression,
            code: "decision.failed".into(),
            diagnostic: "private execution diagnostic".into(),
        },
    ));
    assert_eq!(result_tone(&failed), ResultTone::Failed);
    assert!(result_views::channel_output(&failed, &id("main")).is_none());
    let InspectionPresentationOutcome::Failed(error) = failed.outcome() else {
        panic!()
    };
    let (summary, code) = result_views::inspection_error_display(error);
    assert!(summary.contains("判定规则"));
    assert_eq!(code, "decision.failed");
    assert!(!summary.contains("private"));
    let mut shell = Shell::default();
    let key = shell.begin_inspection(
        ModeSessionIdGenerator::new().next(),
        InspectionScope::Workpiece,
    );
    let _ = update(
        &mut shell,
        Message::InspectionStarted(key, StartProductionInspectionResponse::NoFrame(id("left"))),
    );
    assert!(
        shell
            .inspection_request
            .unwrap()
            .summary(None)
            .contains("申请未受理")
    );
    assert!(shell.presentation.is_none());
}

#[test]
fn result_stage_names_are_resolved_by_pinned_stage_id_even_when_names_repeat() {
    let first = StageId::new("first").unwrap();
    let second = StageId::new("second").unwrap();
    let ids = FrameIdGenerator::new();
    let left = frame(&ids, 1);
    let right = frame(&ids, 2);
    let frames = FrameSet::new([(id("left"), left.clone()), (id("right"), right.clone())]).unwrap();
    use crate::inspection::result::{
        OrderedStageOutput, PixelPointSet, StageOutput, StageOutputType, VisualizationGeometry,
        VisualizationPrimitive, VisualizationSemantic,
    };
    let mut data = output("right");
    data.stage_outputs.push(OrderedStageOutput {
        stage_id: second.clone(),
        output: StageOutput {
            output_type: StageOutputType("shape".into()),
            fields: vec![],
        },
    });
    data.visualization = Visualization::Primitives(vec![VisualizationPrimitive {
        source_stage_id: second.clone(),
        semantic: VisualizationSemantic::BestMatch,
        geometry: VisualizationGeometry::PixelPointSet(PixelPointSet::new(vec![]).unwrap()),
    }]);
    data.defects.push(Defect {
        stage_id: second.clone(),
    });
    let presentation = presentation(
        frames,
        InspectionScope::Workpiece,
        vec![
            PresentationStageIdentity::new(id("left"), first.clone(), "重复名称".into()),
            PresentationStageIdentity::new(id("right"), second.clone(), "重复名称".into()),
        ],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            scope_result: ScopeResult::Workpiece(InspectionDecision::Fail),
            channels: vec![data, output("left")],
        }),
    );
    assert_eq!(
        result_views::stage_label(&presentation, &id("left"), &first),
        "重复名称 (first)"
    );
    assert_eq!(
        result_views::stage_label(&presentation, &id("right"), &second),
        "重复名称 (second)"
    );
    assert_eq!(
        result_views::channel_output(&presentation, &id("right"))
            .unwrap()
            .defects[0]
            .stage_id,
        second
    );
    assert!(
        result_views::channel_output(&presentation, &id("left"))
            .unwrap()
            .defects
            .is_empty()
    );
    for (channel, expected) in [("right", 1), ("left", 0)] {
        let channel = id(channel);
        let input = roi::inspection_render_input(
            presentation.frame_set().get(&channel).unwrap(),
            result_views::channel_output(&presentation, &channel),
        );
        assert_eq!(input.primitives.len(), expected);
    }
    let mut pinned = None;
    frames::PinnedImage::reconcile(&mut pinned, Some(&presentation));
    assert!(pinned.is_none());
    pinned = frames::PinnedImage::new(&presentation, &id("right"));
    let mut shell = Shell {
        presentation: pinned,
        ..Shell::default()
    };
    let key = shell.begin_inspection(
        ModeSessionIdGenerator::new().next(),
        InspectionScope::Workpiece,
    );
    let _ = update(
        &mut shell,
        Message::InspectionStarted(key, StartProductionInspectionResponse::NoFrame(id("right"))),
    );
    assert_eq!(
        shell.presentation.as_ref().unwrap().frame_id,
        right.frame_id()
    );
    let _ = update(
        &mut shell,
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome),
    );
    assert!(shell.presentation.is_none());
}

#[test]
fn refreshing_and_clearing_live_channels_never_replaces_the_pinned_frame() {
    let ids = FrameIdGenerator::new();
    let left = frame(&ids, 1);
    let right = frame(&ids, 2);
    let frames = FrameSet::new([(id("left"), left.clone()), (id("right"), right.clone())]).unwrap();
    let presentation = presentation(
        frames,
        InspectionScope::Workpiece,
        vec![],
        InspectionPresentationOutcome::Completed(InspectionCoreOutput {
            scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
            channels: vec![output("right"), output("left")],
        }),
    );
    let pinned = frames::PinnedImage::new(&presentation, &id("right"));
    let (writer, reader, stop) = crate::frame_store::latest_frame_store_with_shutdown();
    let (other_writer, other_reader) = crate::frame_store::latest_frame_store();
    let mut store = crate::frame_store::ChannelFrameStore::default();
    let session = |device: &str, capture_id| crate::app_controller::snapshot::CameraSessionStatus {
        device_id: device.into(),
        capture_id,
        actor: CameraActorProjection::Capturing,
    };
    let mut status: CameraStatus = [
        (id("right"), session("a", reader.capture_id())),
        (id("left"), session("b", other_reader.capture_id())),
    ]
    .into();
    store.commit(
        [
            (id("left"), other_reader.clone()),
            (id("right"), reader.clone()),
        ]
        .into(),
    );
    let mut live = BTreeMap::new();
    writer.publish(frame(&ids, 4));
    other_writer.publish(left);
    frames::refresh_live(&mut live, &status, &store.reader());
    assert_eq!(live[&id("right")].source_size(), Some((4, 1)));
    assert_eq!(live[&id("left")].source_size(), Some((1, 1)));
    // A skipped unbind snapshot must not permit reuse across capture identities,
    // even with the same frame number in the replacement position.
    let (replacement, reopened) = crate::frame_store::latest_frame_store();
    replacement.publish(frame(&FrameIdGenerator::new(), 3));
    status.insert(id("left"), session("b", reopened.capture_id()));
    assert!(frames::live_image(&live, &id("left"), status.get(&id("left"))).is_none());
    store.commit([(id("left"), reopened), (id("right"), reader.clone())].into());
    frames::refresh_live(&mut live, &status, &store.reader());
    assert_eq!(live[&id("left")].source_size(), Some((3, 1)));
    assert!(frames::live_image(&live, &id("left"), status.get(&id("left"))).is_some());
    store.commit([(id("left"), other_reader), (id("right"), reader)].into());
    frames::refresh_live(&mut live, &status, &store.reader());
    assert!(!live.contains_key(&id("left")));
    stop.clear();
    frames::refresh_live(&mut live, &status, &store.reader());
    assert!(!live.contains_key(&id("right")));
    status.clear();
    frames::refresh_live(&mut live, &status, &store.reader());
    assert!(live.is_empty());
    assert_eq!(pinned.unwrap().frame_id, right.frame_id());
    assert_eq!(
        roi::inspection_render_input(
            &right,
            result_views::channel_output(&presentation, &id("right"))
        )
        .frame_dimensions,
        iced::Size::new(2, 1)
    );
}

#[test]
#[should_panic(expected = "missing its pinned stage identity")]
fn missing_presentation_stage_identity_is_an_internal_contract_break() {
    let presentation = single(completed(ScopeResult::ChannelTest));
    let _ = result_views::stage_label(
        &presentation,
        &id("main"),
        &StageId::new("missing").unwrap(),
    );
}

#[test]
fn feedback_keeps_the_reading_category_during_new_requests() {
    use result_views::{Action, Category};
    let mut shell = Shell::default();
    assert_eq!(shell.feedback.category, Category::Test);
    let _ = update(
        &mut shell,
        Message::Feedback(Action::Select(Category::Reference)),
    );
    let key = shell.begin_inspection(
        ModeSessionIdGenerator::new().next(),
        InspectionScope::Workpiece,
    );
    assert!(shell.inspection_reply(key, Err("busy".into())));
    assert_eq!(shell.feedback.category, Category::Reference);
    assert!(shell.inspection_request.as_ref().unwrap().abnormal(None));
    assert_eq!(ResultTone::Local.label(), "单路完成");
}

#[test]
fn inspection_feedback_requires_the_latest_reply_and_matching_terminal_snapshot() {
    use crate::app_controller::snapshot::{
        AcceptedInspectionStatus, AcceptedInspectionView, InspectionSource,
    };
    let mut shell = Shell::default();
    let active = metadata(InspectionKind::Production);
    let session = active.mode_session_id();
    let mut accepted = AcceptedInspectionView {
        metadata: active.clone(),
        source: InspectionSource {
            channels: vec![],
            draft_content_id: None,
        },
        status: AcceptedInspectionStatus::TimedOut,
    };
    let key = shell.begin_inspection(session, InspectionScope::Workpiece);
    let waiting = shell.inspection_request.as_ref().unwrap();
    assert!(waiting.summary(Some(&accepted)).contains("等待响应"));
    assert!(!waiting.owns_result(Some(&accepted), &active));
    let _ = update(
        &mut shell,
        Message::InspectionStarted(
            key,
            StartProductionInspectionResponse::InspectionAccepted(active.clone()),
        ),
    );
    let current = shell.inspection_request.as_ref().unwrap();
    assert!(current.summary(None).contains("已受理"));
    assert!(current.summary(Some(&accepted)).contains("已超时"));
    let cancelling = InspectionStatus::Cancelling {
        metadata: active.clone(),
        reason: crate::inspection::message::CancellationReason::ReturnHome,
    };
    assert!(
        current
            .summary_with_activity(None, &cancelling)
            .contains("取消中")
    );
    assert!(
        current
            .summary_with_activity(Some(&accepted), &cancelling)
            .contains("已超时")
    );
    assert!(!current.owns_result(Some(&accepted), &active));

    let completed_key = shell.begin_inspection(session, InspectionScope::Workpiece);
    assert!(shell.inspection_reply(completed_key, Ok(&active)));
    accepted.status = AcceptedInspectionStatus::Completed;
    let completed = shell.inspection_request.as_ref().unwrap();
    assert!(completed.owns_result(Some(&accepted), &active));
    let newer = shell.begin_inspection(session, InspectionScope::Workpiece);
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::InspectionStarted(
            key,
            StartProductionInspectionResponse::InspectionAccepted(active.clone()),
        ),
    );
    assert!(shell.command_in_flight);
    let _ = update(
        &mut shell,
        Message::InspectionStarted(
            newer,
            StartProductionInspectionResponse::Busy(active.clone()),
        ),
    );
    let rejected = shell.inspection_request.as_ref().unwrap();
    let summary = rejected.summary(Some(&accepted));
    assert_eq!(
        rejected.summary_with_activity(Some(&accepted), &cancelling),
        summary
    );
    assert!(summary.contains("申请未受理") && !summary.contains('#'));
    assert!(!rejected.owns_result(Some(&accepted), &active));
    shell.reconcile_request(&Screen::Home);
    let _ = update(
        &mut shell,
        Message::InspectionStarted(
            newer,
            StartProductionInspectionResponse::InspectionAccepted(active),
        ),
    );
    assert!(shell.inspection_request.is_none());
}
