use super::*;
use crate::{
    app_controller::snapshot::Screen,
    camera::{CameraStopReason, fake::FakeReceipt},
    frame_store::ChannelFrameReader,
};
use std::{sync::mpsc::Receiver, time::Duration};

fn binding(channel: &str, device: &str) -> CameraBinding {
    CameraBinding {
        channel_id: ChannelId::new(channel).unwrap(),
        device_id: device.into(),
    }
}

fn scheme(channels: &[&str]) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    let channels = channels
        .iter()
        .map(|id| format!(r#"{{"channel_id":"{id}","display_name":"View","stages":[]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(file.path(), format!(r#"{{"format_version":3,"scheme_id":"part","revision":1,"name":"Part","channels":[{channels}],"decision_rule":{{"kind":"always_pass"}}}}"#)).unwrap();
    file
}

fn wait(receipts: &Receiver<FakeReceipt>, expected: FakeReceipt) {
    while receipts.recv_timeout(Duration::from_secs(5)).unwrap() != expected {}
}

async fn start(factory: Arc<MultiDeviceFakeFactory>) -> (AppController, ChannelFrameReader) {
    let config = crate::config::AppConfig::fixed();
    let time = Arc::new(crate::domain::time::SystemTimeDriver::new());
    let (inspection, worker) = crate::inspection::actor::spawn(
        Arc::new(SystemUtcClock),
        time.clone(),
        time,
        config.inspection_execution_timeout,
        config.inspection_cancellation_grace_period,
    );
    let store = ChannelFrameStore::default();
    let reader = store.reader();
    let mut app = spawn_app_controller(
        CameraSessionDependencies::new(
            factory,
            Arc::new(SystemUtcClock),
            Arc::new(FrameIdGenerator::new()),
        ),
        SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
            config.inspection_cancellation_grace_period,
        ))),
        store,
        inspection.client.clone(),
        Arc::new(TestAuthoringService::new(
            Arc::new(editing::MeasureColor),
            Arc::new(editing::ExtractShape),
        )),
        Arc::new(test_presentation_registry()),
        inspection.client.projection(),
        inspection.events,
        AppControllerShutdownDependencies::new(
            inspection.client,
            inspection.driver,
            worker,
            config,
        ),
    );
    app.wait_until_running().await;
    (app, reader)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ordered_query_and_stale_selection_never_open_devices() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let (app, _) = start(factory.clone()).await;
    let file = scheme(&["right", "left"]);
    let path = file.path().to_owned();
    let bindings = vec![binding("right", "a"), binding("left", "b")];
    assert_eq!(
        app.client.list_scheme_channels(path.clone()).await,
        ListSchemeChannelsResponse::SchemeChannels(
            bindings
                .iter()
                .map(|b| ChannelSummary {
                    channel_id: b.channel_id.clone(),
                    display_name: "View".into()
                })
                .collect()
        )
    );
    let id = app
        .client
        .pair(PairingSource::Production(path.clone()))
        .await;
    for changed in [scheme(&["right"]), scheme(&["right", "left", "top"])] {
        std::fs::copy(changed.path(), &path).unwrap();
        assert!(matches!(
            app.client
                .enter_production_mode(path.clone(), id, online(bindings.clone()))
                .await,
            EnterProductionModeResponse::BindingInvalid(_)
        ));
    }
    assert_eq!(factory.counters(), (1, 0, 0));
    assert!(matches!(app.snapshots.borrow().screen, Screen::Home));
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_batches_release_only_new_openings_before_responding() {
    for edit in [false, true] {
        let (factory, receipts) =
            MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera"), ("c", "Camera")]);
        let factory = Arc::new(factory);
        let original = FakeBarrier::new();
        let original_events = factory.push_controlled_script(
            "a",
            [
                FakeCaptureStep::Image(terminal_camera_image()),
                FakeCaptureStep::Block(original.clone()),
                FakeCaptureStep::Image(terminal_camera_image()),
            ],
            None,
            None,
        );
        let temporary = FakeBarrier::new();
        factory.push_script(
            "b",
            [
                FakeCaptureStep::Image(terminal_camera_image()),
                FakeCaptureStep::Block(temporary.clone()),
                FakeCaptureStep::Fail,
            ],
        );
        factory.fail_after_acquire_once("c");
        let (mut app, reader) = start(factory.clone()).await;
        let file = if edit {
            scheme(&["main", "left", "right"])
        } else {
            scheme(&["left", "right"])
        };
        let path = file.path().to_owned();
        let mut edit_session = None;
        let pinned = if edit {
            let session = enter_edit::enter(&app.client, &path).await;
            edit_session = Some(session);
            for _ in 0..2 {
                assert!(matches!(
                    app.client
                        .pair_edit(session, 0, vec![binding("main", "a")], &["left", "right"])
                        .await,
                    ApplyEditBindingsResponse::EditBindingsApplied(_)
                ));
            }
            wait(&original_events, FakeReceipt::Blocking);
            assert_eq!(
                app.client
                    .modify_draft(0, DraftMutation::SetName("Edited".into()))
                    .await,
                ModifyDraftResponse::DraftModified(1)
            );
            Some(reader.latest(&main_channel()).unwrap())
        } else {
            None
        };
        let client = app.client.clone();
        let request = tokio::spawn(async move {
            let mut bindings = vec![binding("right", "c"), binding("left", "b")];
            if let Some(session) = edit_session {
                bindings.push(binding("main", "a"));
                assert!(matches!(
                    client.pair_edit(session, 1, bindings, &[]).await,
                    ApplyEditBindingsResponse::CameraUnavailable(_)
                ));
            } else {
                assert!(matches!(
                    client.pair_production(path, bindings).await,
                    EnterProductionModeResponse::CameraUnavailable(_)
                ));
            }
        });
        wait(&receipts, FakeReceipt::PartialInitializationReleased);
        assert!(reader.latest(&ChannelId::new("left").unwrap()).is_none());
        temporary.release();
        request.await.unwrap();
        assert_eq!(factory.counters().2, usize::from(edit));
        assert!(reader.latest(&ChannelId::new("left").unwrap()).is_none());
        if let Some(frame) = pinned {
            assert!(Arc::ptr_eq(
                &frame,
                &reader.latest(&main_channel()).unwrap()
            ));
            assert!(
                matches!(&app.snapshots.borrow().screen, Screen::Edit(e) if e.draft.draft_version == 1 && e.draft.name == "Edited")
            );
            return_home_after_camera_stop_boundary(&mut app, &original).await;
            enter_edit::enter(&app.client, file.path()).await;
            assert!(app.snapshots.borrow().camera_status.is_empty());
            assert!(reader.latest(&main_channel()).is_none());
        } else {
            assert!(matches!(app.snapshots.borrow().screen, Screen::Home));
        }
        app.client.shutdown().await;
        app.completion.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interruption_during_second_open_rolls_back_before_home_response() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let opening = FakeBarrier::new();
    let closing = FakeBarrier::new();
    let first =
        factory.push_controlled_script("a", [FakeCaptureStep::Fail], None, Some(closing.clone()));
    let second =
        factory.push_controlled_script("b", [FakeCaptureStep::Fail], Some(opening.clone()), None);
    let (app, _) = start(factory.clone()).await;
    let file = scheme(&["main", "left"]);
    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .pair_production(
                file.path().into(),
                vec![binding("left", "b"), binding("main", "a")],
            )
            .await
    });
    wait(&second, FakeReceipt::Opening);
    wait(&first, FakeReceipt::Closing);
    opening.release();
    wait(&second, FakeReceipt::Closed);
    assert!(!request.is_finished());
    closing.release();
    assert_eq!(
        request.await.unwrap(),
        EnterProductionModeResponse::CameraUnavailable(CameraUnavailable {
            channel_id: main_channel(),
            reason: CameraUnavailableReason::CaptureInterrupted
        })
    );
    assert_eq!(factory.counters(), (1, 2, 0));
    assert!(matches!(app.snapshots.borrow().screen, Screen::Home));
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retained_edit_requires_the_original_capture_but_explicit_selection_can_reopen() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let interrupt = FakeBarrier::new();
    let first = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Block(interrupt.clone()),
            FakeCaptureStep::Fail,
        ],
        None,
        None,
    );
    let capture = FakeBarrier::new();
    factory.push_script(
        "a",
        [
            FakeCaptureStep::Block(capture.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
    );
    let (mut app, _) = start(factory.clone()).await;
    let file = scheme(&["main"]);
    let session = enter_edit::enter(&app.client, file.path()).await;
    let target = vec![binding("main", "a")];
    let applied = ApplyEditBindingsResponse::EditBindingsApplied(target.clone());
    assert_eq!(
        app.client.pair_edit(session, 0, target.clone(), &[]).await,
        applied
    );
    wait(&first, FakeReceipt::Blocking);
    let original = app.snapshots.borrow().camera_status[&main_channel()].capture_id;
    let id = app.client.pair(PairingSource::Edit(session)).await;
    let rejected = ApplyEditBindingsResponse::CameraUnavailable(CameraUnavailable {
        channel_id: main_channel(),
        reason: CameraUnavailableReason::CaptureInterrupted,
    });
    let retained = |id, device: &str, expected| {
        app.client.apply_edit_bindings_with_retained(
            id,
            0,
            online(vec![binding("main", device)]),
            vec![(main_channel(), expected)],
        )
    };
    assert_eq!(retained(id, "b", original).await, rejected);
    interrupt.release();
    wait(&first, FakeReceipt::Closed);
    assert_eq!(retained(id, "a", original).await, rejected);
    assert_eq!(factory.counters(), (2, 1, 0));
    assert_eq!(
        app.client.apply_edit_bindings(id, 0, online(target)).await,
        applied
    );
    let replacement = app.snapshots.borrow().camera_status[&main_channel()].capture_id;
    assert_ne!(replacement, original);
    let id = app.client.pair(PairingSource::Edit(session)).await;
    assert_eq!(retained(id, "a", original).await, rejected);
    assert_eq!(retained(id, "a", replacement).await, applied);
    assert_eq!(factory.counters(), (3, 2, 1));
    return_home_after_camera_stop_boundary(&mut app, &capture).await;
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_close_cannot_retire_replacement_or_skip_home_cleanup() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let interrupt = FakeBarrier::new();
    let closing = FakeBarrier::new();
    let capture = FakeBarrier::new();
    let first = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(interrupt.clone()),
            FakeCaptureStep::Fail,
        ],
        None,
        Some(closing.clone()),
    );
    let second = factory.push_controlled_script(
        "b",
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(capture.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    );
    let (mut app, reader) = start(factory.clone()).await;
    let file = scheme(&["main"]);
    let session = enter_edit::enter(&app.client, file.path()).await;
    assert!(matches!(
        app.client
            .pair_edit(session, 0, vec![binding("main", "a")], &[])
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(_)
    ));
    wait(&first, FakeReceipt::Blocking);
    let old = reader.latest(&main_channel()).unwrap();
    interrupt.release();
    wait(&first, FakeReceipt::Closing);
    app.snapshots
        .wait_for(|s| {
            s.camera_status.get(&main_channel()).map(|s| &s.actor)
                == Some(&CameraActorProjection::Stopping(
                    CameraStopReason::CaptureInterrupted,
                ))
        })
        .await
        .unwrap();
    assert!(reader.latest(&main_channel()).is_none());
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::CameraUnavailable(CameraUnavailable {
            channel_id: main_channel(),
            reason: CameraUnavailableReason::CaptureInterrupted
        })
    );
    let client = app.client.clone();
    let replacement = tokio::spawn(async move {
        client
            .pair_edit(session, 0, vec![binding("main", "b")], &[])
            .await
    });
    wait(&second, FakeReceipt::Blocking);
    assert!(!replacement.is_finished());
    closing.release();
    wait(&first, FakeReceipt::Closed);
    assert!(matches!(
        replacement.await.unwrap(),
        ApplyEditBindingsResponse::EditBindingsApplied(_)
    ));
    let new = reader.latest(&main_channel()).unwrap();
    assert_ne!(old.frame_id(), new.frame_id());
    assert!(matches!(
        app.client
            .pair_edit(session, 0, vec![binding("main", "b")], &[])
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(_)
    ));
    assert_eq!(
        app.snapshots.borrow().camera_status[&main_channel()].actor,
        CameraActorProjection::Capturing
    );
    assert!(Arc::ptr_eq(&new, &reader.latest(&main_channel()).unwrap()));
    return_home_after_camera_stop_boundary(&mut app, &capture).await;
    assert_eq!(factory.counters(), (3, 2, 0));
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_requests_all_stops_before_waiting_and_attaches_repeat() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let gates = [FakeBarrier::new(), FakeBarrier::new()];
    for (id, gate) in ["a", "b"].into_iter().zip(&gates) {
        factory.push_script(
            id,
            [
                FakeCaptureStep::Block(gate.clone()),
                FakeCaptureStep::Image(terminal_camera_image()),
            ],
        );
    }
    let (mut app, _) = start(factory.clone()).await;
    let file = scheme(&["main", "left"]);
    let id = app
        .client
        .pair(PairingSource::Production(file.path().into()))
        .await;
    assert!(matches!(
        app.client
            .enter_production_mode(
                file.path().into(),
                id,
                online(vec![binding("main", "a"), binding("left", "b")])
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    let (first, mut first_response) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::Shutdown(first))
        .await
        .unwrap();
    app.snapshots
        .wait_for(|s| {
            s.lifecycle == ApplicationLifecycle::ShuttingDown
                && s.camera_status.len() == 2
                && s.camera_status
                    .values()
                    .all(|v| matches!(v.actor, CameraActorProjection::Stopping(_)))
        })
        .await
        .unwrap();
    let (repeat, mut repeat_response) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::Shutdown(repeat))
        .await
        .unwrap();
    gates[0].release();
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.camera_status.get(&main_channel()).map(|s| &s.actor),
                Some(CameraActorProjection::Stopped(_))
            )
        })
        .await
        .unwrap();
    assert_eq!(
        app.client.apply_edit_bindings(id, 0, vec![]).await,
        ApplyEditBindingsResponse::ShuttingDown
    );
    assert_eq!(
        app.client.list_scheme_channels(file.path().into()).await,
        ListSchemeChannelsResponse::ShuttingDown
    );
    assert_eq!(
        first_response.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    assert_eq!(
        repeat_response.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    gates[1].release();
    first_response.await.unwrap();
    repeat_response.await.unwrap();
    app.completion.await.unwrap();
    assert_eq!(factory.counters(), (1, 2, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edit_swaps_devices_in_draft_order_and_reuses_both_captures() {
    let (factory, _) =
        MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera"), ("c", "Camera")]);
    let factory = Arc::new(factory);
    let capture = FakeBarrier::new();
    for device in ["a", "b", "c"] {
        factory.push_script(
            device,
            [
                FakeCaptureStep::Block(capture.clone()),
                FakeCaptureStep::Image(terminal_camera_image()),
            ],
        );
    }
    let (mut app, _) = start(factory.clone()).await;
    let file = scheme(&["right", "main", "left"]);
    let session = enter_edit::enter(&app.client, file.path()).await;
    let right = binding("right", "a");
    let main = binding("main", "b");
    let left = binding("left", "c");
    assert_eq!(
        app.client
            .pair_edit(session, 0, vec![main.clone(), right.clone()], &["left"])
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(vec![right.clone(), main.clone()])
    );
    let before = app.snapshots.borrow().camera_status.clone();
    let id = app.client.pair(PairingSource::Edit(session)).await;
    assert_eq!(
        app.client.apply_edit_bindings(id, 9, vec![]).await,
        ApplyEditBindingsResponse::DraftVersionConflict {
            expected: 9,
            actual: 0
        }
    );
    assert!(matches!(
        app.client.apply_edit_bindings(id, 0, vec![]).await,
        ApplyEditBindingsResponse::BindingInvalid(_)
    ));
    assert_eq!(app.snapshots.borrow().camera_status, before);
    let swapped = vec![binding("right", "b"), binding("main", "a"), left];
    assert_eq!(
        app.client
            .apply_edit_bindings(id, 0, online(swapped.clone()))
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(swapped)
    );
    assert_eq!(
        app.snapshots.borrow().camera_status[&main.channel_id].capture_id,
        before[&right.channel_id].capture_id
    );
    assert_eq!(
        app.snapshots.borrow().camera_status[&right.channel_id].capture_id,
        before[&main.channel_id].capture_id
    );
    assert_eq!(factory.counters(), (2, 3, 3));
    let client = app.client.clone();
    let home = tokio::spawn(async move { client.return_home().await });
    app.snapshots
        .wait_for(|s| {
            s.camera_status.len() == 3
                && s.camera_status
                    .values()
                    .all(|v| matches!(v.actor, CameraActorProjection::Stopping(_)))
        })
        .await
        .unwrap();
    capture.release();
    assert_eq!(home.await.unwrap(), ReturnHomeResponse::ReturnedHome);
    assert_eq!(factory.counters(), (2, 3, 0));
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_test_pins_only_its_channel_and_workpiece_requires_even_empty_channels() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera")]);
    let factory = Arc::new(factory);
    let capture = FakeBarrier::new();
    let events = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(capture.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    );
    let (mut app, reader) = start(factory).await;
    let file = scheme(&["right", "main", "left"]);
    let session = enter_edit::enter(&app.client, file.path()).await;
    assert!(matches!(
        app.client
            .pair_edit(session, 0, vec![binding("main", "a")], &["right", "left"])
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(_)
    ));
    wait(&events, FakeReceipt::Blocking);
    let pinned = reader.latest(&main_channel()).unwrap();
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::CameraUnavailable(CameraUnavailable {
            channel_id: ChannelId::new("right").unwrap(),
            reason: CameraUnavailableReason::NotOpened
        })
    );
    let dangling =
        crate::scheme::DecisionRule::Expression(crate::scheme::Expression::StageOutputRef {
            stage_id: crate::domain::id::StageId::new("missing").unwrap(),
            field_id: crate::domain::id::DecisionFieldId::new("matched").unwrap(),
        });
    assert_eq!(
        app.client
            .modify_draft(0, DraftMutation::SetDecisionRule(dangling))
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    let scope = InspectionScope::Channel(main_channel());
    let StartTestInspectionResponse::InspectionAccepted(metadata) =
        app.client.start_test_inspection(scope.clone()).await
    else {
        panic!("expected local test")
    };
    assert_eq!(metadata.scope(), &scope);
    assert_eq!(
        metadata.frame_ids(),
        &[(main_channel(), pinned.frame_id())].into()
    );
    let ready = app
        .snapshots
        .wait_for(|s| matches!(&s.screen, Screen::Edit(edit) if edit.presentation.is_some()))
        .await
        .unwrap();
    let Screen::Edit(edit) = &ready.screen else {
        unreachable!()
    };
    let source = edit.presentation_source.as_ref().unwrap();
    assert_eq!(source.channels.len(), 1);
    assert_eq!(source.channels[0].channel_id, main_channel());
    assert_eq!(source.draft_content_id, Some(edit.draft.draft_content_id));
    let presentation = edit.presentation.as_ref().unwrap();
    assert_eq!(presentation.metadata(), &metadata);
    assert!(Arc::ptr_eq(
        presentation.frame_set().get(&main_channel()).unwrap(),
        &pinned
    ));
    assert!(
        matches!(presentation.outcome(), InspectionPresentationOutcome::Completed(output) if output.scope_result == ScopeResult::ChannelTest)
    );
    drop(ready);
    return_home_after_camera_stop_boundary(&mut app, &capture).await;
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn production_enters_before_first_frame_and_pins_both_empty_channels_by_id() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let factory = Arc::new(factory);
    let first = FakeBarrier::new();
    let stop = FakeBarrier::new();
    let left = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(stop.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    );
    let right = factory.push_controlled_script(
        "b",
        [
            FakeCaptureStep::Block(first.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(stop.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    );
    let (mut app, reader) = start(factory).await;
    let file = scheme(&["right", "main"]);
    assert!(matches!(
        app.client
            .pair_production(
                file.path().into(),
                vec![binding("main", "a"), binding("right", "b")]
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    wait(&left, FakeReceipt::Blocking);
    wait(&right, FakeReceipt::Blocking);
    let right_id = ChannelId::new("right").unwrap();
    let pinned = reader.latest(&main_channel()).unwrap();
    let count = Arc::strong_count(&pinned);
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame(right_id.clone())
    );
    assert_eq!(Arc::strong_count(&pinned), count);
    first.release();
    wait(&right, FakeReceipt::Blocking);
    let second = reader.latest(&right_id).unwrap();
    let StartProductionInspectionResponse::InspectionAccepted(metadata) =
        app.client.start_production_inspection().await
    else {
        panic!("expected production inspection")
    };
    assert_eq!(metadata.scope(), &InspectionScope::Workpiece);
    assert_eq!(
        metadata.frame_ids(),
        &[
            (main_channel(), pinned.frame_id()),
            (right_id, second.frame_id())
        ]
        .into()
    );
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Production(screen) = &snapshot.screen else {
            panic!()
        };
        let source = &screen.latest_accepted.as_ref().unwrap().source;
        assert_eq!(
            source
                .channels
                .iter()
                .map(|c| c.channel_id.as_str())
                .collect::<Vec<_>>(),
            ["right", "main"]
        );
        assert_eq!(source.draft_content_id, None);
    }
    let client = app.client.clone();
    let home = tokio::spawn(async move { client.return_home().await });
    app.snapshots
        .wait_for(|s| {
            s.camera_status.len() == 2
                && s.camera_status
                    .values()
                    .all(|status| matches!(status.actor, CameraActorProjection::Stopping(_)))
        })
        .await
        .unwrap();
    stop.release();
    assert_eq!(home.await.unwrap(), ReturnHomeResponse::ReturnedHome);
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

mod editing;
mod pairing;
