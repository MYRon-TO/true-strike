use super::*;

fn cameras() -> Arc<MultiDeviceFakeFactory> {
    Arc::new(MultiDeviceFakeFactory::new([("b", "Camera"), ("a", "Camera")]).0)
}

fn script(
    factory: &MultiDeviceFakeFactory,
    device: &str,
    gate: &FakeBarrier,
) -> Receiver<FakeReceipt> {
    factory.push_controlled_script(
        device,
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(gate.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    )
}

async fn begin(client: &AppControllerClient, source: PairingSource) -> PairingId {
    let BeginPairingResponse::PairingStarted {
        pairing_id,
        devices,
    } = client.begin_pairing(source).await
    else {
        panic!("pairing failed")
    };
    assert_eq!(
        devices
            .iter()
            .map(|d| (d.device_id.as_str(), d.display_name.as_str()))
            .collect::<Vec<_>>(),
        [("b", "Camera"), ("a", "Camera")]
    );
    pairing_id
}

async fn preview(client: &AppControllerClient, id: PairingId, device: &str) -> CaptureId {
    let StartDevicePreviewResponse::PreviewStarted(capture) =
        client.start_device_preview(id, device.into()).await
    else {
        panic!("preview failed")
    };
    capture
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_guards_batches_refresh_and_home_release() {
    let factory = cameras();
    let first = FakeBarrier::new();
    let events = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Block(first.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    );
    factory.fail_after_acquire_once("b");
    let second = FakeBarrier::new();
    let next = script(&factory, "b", &second);
    let (mut app, reader) = start(factory.clone()).await;
    let client = &app.client;
    let source = PairingSource::Production("part".into());
    assert_eq!(
        client
            .begin_pairing(PairingSource::Edit(ModeSessionIdGenerator::new().next()))
            .await,
        BeginPairingResponse::PairingInvalid(PairingInvalid::SourceMismatch)
    );
    let id = begin(client, source.clone()).await;
    assert_eq!(
        client.begin_pairing(source.clone()).await,
        BeginPairingResponse::PairingInvalid(PairingInvalid::AlreadyActive)
    );
    assert_eq!(
        client.enter_edit_mode("part".into()).await,
        EnterEditModeResponse::PairingInvalid(PairingInvalid::AlreadyActive)
    );
    assert_eq!(
        client.enter_production_mode("part".into(), vec![]).await,
        EnterProductionModeResponse::PairingInvalid(PairingInvalid::AlreadyActive)
    );
    assert_eq!(
        client.start_device_preview(id, "Camera".into()).await,
        StartDevicePreviewResponse::PairingInvalid(PairingInvalid::UnknownDevice)
    );
    assert_eq!(
        client.stop_device_preview(id, "x".into()).await,
        StopDevicePreviewResponse::PairingInvalid(PairingInvalid::UnknownDevice)
    );
    assert_eq!(factory.counters(), (1, 0, 0));
    let capture = preview(client, id, "a").await;
    wait(&events, FakeReceipt::Blocking);
    assert!(reader.latest_for_capture(capture).is_none());
    assert_eq!(preview(client, id, "a").await, capture);
    assert!(matches!(
        client.start_device_preview(id, "b".into()).await,
        StartDevicePreviewResponse::PreviewUnavailable {
            reason: CameraUnavailableReason::OpenFailed(_),
            ..
        }
    ));
    assert_eq!(factory.counters(), (1, 2, 1));
    let (stopped, ()) = tokio::join!(client.stop_device_preview(id, "a".into()), async {
        app.snapshots
            .wait_for(|s| s.pairing_status.as_ref().unwrap().previews.is_empty())
            .await
            .unwrap();
        first.release();
    });
    assert_eq!(stopped, StopDevicePreviewResponse::PreviewStopped);
    assert_eq!(client.stop_device_preview(id, "a".into()).await, stopped);
    assert_eq!(factory.counters(), (1, 2, 0));
    assert_eq!(
        client.cancel_pairing(id).await,
        CancelPairingResponse::PairingCancelled
    );
    let fresh = begin(client, source).await;
    assert_ne!(id, fresh);
    let new = preview(client, fresh, "b").await;
    wait(&next, FakeReceipt::Blocking);
    assert_eq!(
        client.cancel_pairing(id).await,
        CancelPairingResponse::PairingInvalid(PairingInvalid::StalePairing)
    );
    assert_eq!(
        client.stop_device_preview(id, "b".into()).await,
        StopDevicePreviewResponse::PairingInvalid(PairingInvalid::StalePairing)
    );
    assert!(reader.latest_for_preview(id, "b", new).is_none());
    assert!(reader.latest_for_preview(fresh, "b", new).is_some());
    let (returned, ()) = tokio::join!(client.return_home(), async {
        app.snapshots
            .wait_for(|s| s.pairing_status.is_none())
            .await
            .unwrap();
        second.release();
    });
    assert_eq!(returned, ReturnHomeResponse::ReturnedHome);
    assert!(reader.latest_for_capture(new).is_none());
    assert_eq!(factory.counters(), (2, 3, 0));
    client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edit_previews_share_bindings_but_never_supply_offline_inputs() {
    let factory = cameras();
    let formal = FakeBarrier::new();
    let temporary = FakeBarrier::new();
    let a = script(&factory, "a", &formal);
    let b = script(&factory, "b", &temporary);
    let (mut app, reader) = start(factory.clone()).await;
    let client = &app.client;
    let file = scheme(&["main", "other"]);
    let previous = enter_edit::enter(client, file.path()).await;
    client.return_home().await;
    let session = enter_edit::enter(client, file.path()).await;
    assert_eq!(
        client.begin_pairing(PairingSource::Edit(previous)).await,
        BeginPairingResponse::PairingInvalid(PairingInvalid::SourceMismatch)
    );
    assert!(matches!(
        client.open_edit_channels(vec![binding("main", "a")]).await,
        OpenEditChannelsResponse::ChannelsOpened(_)
    ));
    wait(&a, FakeReceipt::Blocking);
    let bound = app.snapshots.borrow().camera_status[&main_channel()].clone();
    let id = begin(client, PairingSource::Edit(session)).await;
    assert_eq!(
        client.open_edit_channels(vec![binding("other", "b")]).await,
        OpenEditChannelsResponse::PairingInvalid(PairingInvalid::AlreadyActive)
    );
    assert_eq!(preview(client, id, "a").await, bound.capture_id);
    assert_eq!(
        client.stop_device_preview(id, "a".into()).await,
        StopDevicePreviewResponse::PreviewStopped
    );
    assert!(
        reader
            .latest_for_preview(id, "a", bound.capture_id)
            .is_none()
    );
    assert_eq!(preview(client, id, "a").await, bound.capture_id);
    let capture = preview(client, id, "b").await;
    wait(&b, FakeReceipt::Blocking);
    assert_eq!(factory.counters(), (1, 2, 2));
    assert!(reader.latest_for_preview(id, "b", capture).is_some());
    assert!(
        reader
            .latest_for_channel(&main_channel(), capture)
            .is_none()
    );
    let other = ChannelId::new("other").unwrap();
    assert!(reader.latest(&other).is_none());
    assert_eq!(
        client
            .start_test_inspection(InspectionScope::Channel(other.clone()))
            .await,
        StartTestInspectionResponse::CameraUnavailable(CameraUnavailable {
            channel_id: other.clone(),
            reason: CameraUnavailableReason::NotOpened
        })
    );
    let roi = crate::scheme::NormalizedRoi {
        x: 0.,
        y: 0.,
        width: 1.,
        height: 1.,
    };
    assert_eq!(
        client
            .extract_color_target_from(
                0,
                ColorExtractionSource::NewStage {
                    channel_id: other.clone(),
                    stage_id: crate::domain::id::StageId::new("new").unwrap(),
                    roi
                }
            )
            .await,
        ExtractColorTargetResponse::NoFrame
    );
    assert_eq!(
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: other,
                    search_roi: roi,
                    preprocessing: ShapePreprocessing {
                        low_threshold: 40,
                        high_threshold: 80
                    }
                }
            )
            .await,
        ExtractShapeTemplateResponse::NoFrame
    );
    let (cancelled, ()) = tokio::join!(client.cancel_pairing(id), async {
        app.snapshots
            .wait_for(|s| s.pairing_status.is_none())
            .await
            .unwrap();
        temporary.release();
    });
    assert_eq!(cancelled, CancelPairingResponse::PairingCancelled);
    assert_eq!(factory.counters(), (1, 2, 1));
    assert_eq!(app.snapshots.borrow().camera_status[&main_channel()], bound);
    assert!(
        reader
            .latest_for_channel(&main_channel(), bound.capture_id)
            .is_some()
    );
    assert!(
        reader
            .latest_for_preview(id, "a", bound.capture_id)
            .is_none()
    );
    return_home_after_camera_stop_boundary(&mut app, &formal).await;
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupted_preview_reopens_after_close_and_shutdown_drains_replacement() {
    let factory = cameras();
    let interrupt = FakeBarrier::new();
    let closing = FakeBarrier::new();
    let events = factory.push_controlled_script(
        "a",
        [
            FakeCaptureStep::Image(terminal_camera_image()),
            FakeCaptureStep::Block(interrupt.clone()),
            FakeCaptureStep::Fail,
        ],
        None,
        Some(closing.clone()),
    );
    let replacement = FakeBarrier::new();
    let next = script(&factory, "a", &replacement);
    let opening = FakeBarrier::new();
    let peer = FakeBarrier::new();
    let peer_events = factory.push_controlled_script(
        "b",
        [
            FakeCaptureStep::Block(peer.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        Some(opening.clone()),
        None,
    );
    let (mut app, reader) = start(factory.clone()).await;
    let id = begin(&app.client, PairingSource::Production("part".into())).await;
    let old = preview(&app.client, id, "a").await;
    wait(&events, FakeReceipt::Blocking);
    let pinned = reader.latest_for_preview(id, "a", old).unwrap();
    // Opening the peer must neither block interruption handling nor end the foreground command.
    let client = app.client.clone();
    let peer_open = tokio::spawn(async move { preview(&client, id, "b").await });
    wait(&peer_events, FakeReceipt::Opening);
    interrupt.release();
    wait(&events, FakeReceipt::Closing);
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::StartingDevicePreview,
                    ..
                }
            ) && matches!(
                s.pairing_status.as_ref().unwrap().previews["a"].actor,
                CameraActorProjection::Stopping(CameraStopReason::CaptureInterrupted)
            )
        })
        .await
        .unwrap();
    assert!(!peer_open.is_finished());
    opening.release();
    peer_open.await.unwrap();
    wait(&peer_events, FakeReceipt::Blocking);
    assert!(reader.latest_for_capture(old).is_none());
    let (new, ()) = tokio::join!(preview(&app.client, id, "a"), async {
        app.snapshots
            .wait_for(|s| {
                matches!(
                    s.command_status,
                    CommandStatus::Executing {
                        operation: ForegroundOperation::StartingDevicePreview,
                        ..
                    }
                ) && matches!(
                    s.pairing_status.as_ref().unwrap().previews["a"].actor,
                    CameraActorProjection::Stopping(CameraStopReason::CaptureInterrupted)
                )
            })
            .await
            .unwrap();
        assert_eq!(factory.counters(), (1, 2, 2));
        closing.release();
    });
    wait(&next, FakeReceipt::Blocking);
    assert_ne!(old, new);
    assert!(reader.latest_for_preview(id, "a", old).is_none());
    assert_ne!(
        pinned.frame_id(),
        reader.latest_for_preview(id, "a", new).unwrap().frame_id()
    );
    let (_, ()) = tokio::join!(app.client.shutdown(), async {
        app.snapshots
            .wait_for(|s| {
                s.lifecycle == ApplicationLifecycle::ShuttingDown && s.pairing_status.is_none()
            })
            .await
            .unwrap();
        assert_eq!(
            app.client.cancel_pairing(id).await,
            CancelPairingResponse::ShuttingDown
        );
        assert!(reader.latest_for_preview(id, "a", new).is_none());
        peer.release();
        replacement.release();
    });
    app.completion.await.unwrap();
    assert_eq!(factory.counters(), (1, 3, 0));
    assert!(reader.latest_for_capture(new).is_none());
}
