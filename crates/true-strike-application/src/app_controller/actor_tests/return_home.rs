use super::*;
use crate::camera::CameraStopReason;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn return_home_strict_order_clears_store_cancels_before_response_and_preserves_fifo() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let ((mut app, camera, barrier, writer, inspection, _projection, _events), shared_factory) =
        recording_controller_with_shared_factory();
    app.wait_until_running().await;
    let old_session = inspection::enter(&app.client, file.path()).await;

    let stored_frame = frame(99);
    let stored_weak = Arc::downgrade(&stored_frame);
    writer.publish(stored_frame);
    assert!(stored_weak.upgrade().is_some());

    let snapshot = app.snapshots.clone();
    let probe_stored_weak = stored_weak.clone();
    let cancel_gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let probe_cancel_gate = cancel_gate.clone();
    let (cancel_started, cancel_started_rx) = oneshot::channel();
    let cancel_started = Mutex::new(Some(cancel_started));
    *inspection.cancel_probe.lock().unwrap() = Some(Box::new(move || {
        assert!(matches!(
            snapshot.borrow().screen,
            crate::app_controller::snapshot::Screen::Home
        ));
        assert_eq!(snapshot.borrow().camera_status, CameraStatus::new());
        assert!(probe_stored_weak.upgrade().is_none());
        cancel_started
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .send(())
            .unwrap();
        let (lock, condition) = &*probe_cancel_gate;
        let released = lock.lock().unwrap();
        drop(
            condition
                .wait_while(released, |released| !*released)
                .unwrap(),
        );
    }));

    let (return_response, mut returned) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::ReturnHome(return_response))
        .await
        .unwrap();
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                snapshot.camera_status.get(&main_channel()).map(|s| s.actor),
                Some(CameraActorProjection::Stopping(_))
            )
        })
        .await
        .expect("snapshot sender closed before Camera entered Stopping");
    assert!(matches!(
        app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Production(_)
    ));
    assert!(stored_weak.upgrade().is_some());

    let (enumerated, mut enumeration) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::BeginPairing {
            source: PairingSource::Production(file.path().into()),
            respond: enumerated,
        })
        .await
        .unwrap();
    assert!(matches!(
        enumeration.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));

    barrier.release();
    cancel_started_rx.await.unwrap();
    assert!(matches!(
        returned.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert!(matches!(
        enumeration.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));

    barrier.reset();
    let competitor = crate::camera::actor::spawn_camera_actor(
        crate::frame_store::latest_frame_store().0,
        shared_factory,
        Arc::new(SystemUtcClock),
        FrameIdGenerator::new(),
    );
    let mut competitor_projection = competitor.client.projection();
    assert_eq!(
        competitor.client.open("camera-0".into()).await,
        crate::camera::message::OpenCameraResponse::CameraCapturing
    );
    let competitor_stop_client = competitor.client.clone();
    let competitor_stop = tokio::spawn(async move { competitor_stop_client.stop().await });
    competitor_projection
        .wait_for(|projection| {
            *projection == CameraActorProjection::Stopping(CameraStopReason::Requested)
        })
        .await
        .expect("competitor projection closed before Stopping");
    barrier.release();
    assert_eq!(
        competitor_stop.await.unwrap(),
        crate::camera::message::StopCameraResponse::CameraStopped
    );
    competitor.shutdown.finish(competitor.completion).await;

    let (lock, condition) = &*cancel_gate;
    *lock.lock().unwrap() = true;
    condition.notify_one();
    assert_eq!(returned.await.unwrap(), ReturnHomeResponse::ReturnedHome);
    assert!(matches!(
        enumeration.await.unwrap(),
        BeginPairingResponse::PairingStarted { .. }
    ));
    assert_eq!(&*inspection.cancellations.lock().unwrap(), &[old_session]);

    assert_eq!(
        app.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert_eq!(inspection.cancellations.lock().unwrap().len(), 1);
    assert!(stored_weak.upgrade().is_none());

    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn latest_frame_store_is_empty_between_mode_sessions_and_after_return_home() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let (mut app, camera, barrier, writer, inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;

    let first_session = inspection::enter(&app.client, file.path()).await;
    let first_frame = frame(1);
    let first_weak = Arc::downgrade(&first_frame);
    writer.publish(first_frame);
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(first_weak.upgrade().is_none());

    barrier.reset();
    let second_session = inspection::enter(&app.client, file.path()).await;
    assert_ne!(first_session, second_session);
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame(main_channel())
    );
    assert_eq!(inspection.requests.lock().unwrap().len(), 0);

    let second_frame = frame(2);
    let second_weak = Arc::downgrade(&second_frame);
    writer.publish(second_frame);
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(second_weak.upgrade().is_none());
    assert_eq!(
        &*inspection.cancellations.lock().unwrap(),
        &[first_session, second_session]
    );

    app.completion.abort();
    camera.completion.abort();
}
