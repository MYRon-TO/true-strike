use super::super::shutdown::{wait_with_deadline, wait_without_deadline};
use super::*;

fn shutdown_snapshots(
    camera: CameraActorProjection,
    inspection: &InspectionActorProjection,
) -> watch::Sender<AppViewSnapshot> {
    watch::channel(compose_snapshot(
        ApplicationLifecycle::ShuttingDown,
        None,
        camera,
        inspection,
        CommandStatus::Idle,
        &crate::application::presentation::OperatorPresentationRegistry::default(),
    ))
    .0
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_is_unique_rejects_commands_and_terminates_after_components_close() {
    let barrier = FakeBarrier::new();
    let (factory, receipts) = FakeCameraFactory::scripted(
        [
            FakeCaptureStep::Block(barrier.clone()),
            FakeCaptureStep::Image(FakeSourceImage {
                width: 1,
                height: 1,
                stride: 3,
                format: FakePixelFormat::Rgb8,
                bytes: vec![0, 0, 0],
            }),
        ],
        false,
    );
    let mut application =
        crate::bootstrap::start_application_with_camera_factory(Arc::new(factory)).await;
    let config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(config.path(), VALID_EMPTY).unwrap();
    assert!(matches!(
        application
            .client
            .enter_edit_mode(config.path().into(), "camera-0".into())
            .await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    assert_eq!(
        receipts.recv().unwrap(),
        crate::camera::fake::FakeReceipt::Started
    );
    assert_eq!(
        receipts.recv().unwrap(),
        crate::camera::fake::FakeReceipt::Blocking
    );
    let first_client = application.client.clone();
    let second_client = application.client.clone();
    let first = tokio::spawn(async move { first_client.shutdown().await });

    application
        .snapshots
        .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::ShuttingDown)
        .await
        .expect("shutdown snapshot sender closed");

    assert_eq!(
        application
            .client
            .enter_edit_mode(PathBuf::from("ignored"), "camera-0".into())
            .await,
        EnterEditModeResponse::ShuttingDown
    );
    assert_eq!(
        application
            .client
            .enter_production_mode(PathBuf::from("ignored"), "camera-0".into())
            .await,
        EnterProductionModeResponse::ShuttingDown
    );
    assert_eq!(
        application
            .client
            .modify_draft(0, DraftMutation::SetName("ignored".into()))
            .await,
        ModifyDraftResponse::ShuttingDown
    );
    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::ShuttingDown
    );
    assert_eq!(
        application.client.save_draft().await,
        SaveDraftResponse::ShuttingDown
    );
    assert_eq!(
        application
            .client
            .extract_color_target(0, crate::domain::id::StageId::new("ignored").unwrap())
            .await,
        ExtractColorTargetResponse::ShuttingDown
    );
    assert_eq!(
        application
            .client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    search_roi: crate::scheme::NormalizedRoi {
                        x: 0.0,
                        y: 0.0,
                        width: 1.0,
                        height: 1.0,
                    },
                    preprocessing: ShapePreprocessing {
                        low_threshold: 40,
                        high_threshold: 80,
                    },
                },
            )
            .await,
        ExtractShapeTemplateResponse::ShuttingDown
    );
    assert_eq!(
        application.client.start_test_inspection().await,
        StartTestInspectionResponse::ShuttingDown
    );
    assert_eq!(
        application.client.start_production_inspection().await,
        StartProductionInspectionResponse::ShuttingDown
    );
    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ShuttingDown
    );
    assert_eq!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::ShuttingDown
    );
    let second = tokio::spawn(async move { second_client.shutdown().await });

    barrier.release();
    assert_eq!(first.await.unwrap(), ShutdownCompleted);
    assert_eq!(second.await.unwrap(), ShutdownCompleted);
    application
        .snapshots
        .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::Terminated)
        .await
        .expect("terminated snapshot sender closed");
    assert!(matches!(
        application.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Unavailable
    ));
    assert_eq!(
        application.snapshots.borrow().command_status,
        CommandStatus::Idle
    );
    drop(application.runtime);
}

#[derive(Clone, Copy)]
enum ShutdownOrigin {
    Home,
    Edit,
    Production,
}

async fn shutdown_from(origin: ShutdownOrigin) {
    let capture = FakeBarrier::new();
    let (factory, receipts) = FakeCameraFactory::scripted(
        [
            FakeCaptureStep::Image(FakeSourceImage {
                width: 1,
                height: 1,
                stride: 3,
                format: FakePixelFormat::Rgb8,
                bytes: vec![1, 2, 3],
            }),
            FakeCaptureStep::Block(capture.clone()),
            FakeCaptureStep::Image(FakeSourceImage {
                width: 1,
                height: 1,
                stride: 3,
                format: FakePixelFormat::Rgb8,
                bytes: vec![0, 0, 0],
            }),
        ],
        false,
    );
    let (stage_tx, mut stages) = mpsc::unbounded_channel();
    let mut application =
        crate::bootstrap::start_application_with_camera_factory_and_shutdown_receipts(
            Arc::new(factory),
            stage_tx,
        )
        .await;
    let config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(config.path(), VALID_EMPTY).unwrap();
    match origin {
        ShutdownOrigin::Home => {}
        ShutdownOrigin::Edit => assert!(matches!(
            application
                .client
                .enter_edit_mode(config.path().into(), "camera-0".into())
                .await,
            EnterEditModeResponse::EnteredEditMode(_)
        )),
        ShutdownOrigin::Production => assert!(matches!(
            application
                .client
                .enter_production_mode(config.path().into(), "camera-0".into())
                .await,
            EnterProductionModeResponse::EnteredProductionMode(_)
        )),
    }
    if !matches!(origin, ShutdownOrigin::Home) {
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ImageAcquired);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ClockRead);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Converted);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
        assert!(application.latest_frame.latest().is_some());
    }
    let client = application.client.clone();
    let completed = tokio::spawn(async move { client.shutdown().await });
    if matches!(origin, ShutdownOrigin::Home) {
        application
            .snapshots
            .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::ShuttingDown)
            .await
            .expect("shutdown snapshot sender closed");
        assert!(
            receipts.try_recv().is_err(),
            "shutdown without an active session must not open or stop a camera"
        );
    } else {
        application
            .snapshots
            .wait_for(|snapshot| {
                snapshot.lifecycle == ApplicationLifecycle::ShuttingDown
                    && snapshot.camera_status
                        == crate::app_controller::snapshot::CameraStatus::Stopping
            })
            .await
            .expect("shutdown snapshot sender closed before Camera entered Stopping");
        assert!(matches!(
            application.snapshots.borrow().screen,
            crate::app_controller::snapshot::Screen::Unavailable
        ));
        assert!(application.latest_frame.latest().is_some());
        capture.release();
    }
    assert_eq!(completed.await.unwrap(), ShutdownCompleted);
    let expected_stages: &[ShutdownStage] = if matches!(origin, ShutdownOrigin::Home) {
        &[
            ShutdownStage::InspectionIdle,
            ShutdownStage::WorkerClosed,
            ShutdownStage::ActorClosed,
            ShutdownStage::StoreCleared,
        ]
    } else {
        &[
            ShutdownStage::CameraStopped,
            ShutdownStage::InspectionIdle,
            ShutdownStage::WorkerClosed,
            ShutdownStage::ActorClosed,
            ShutdownStage::StoreCleared,
        ]
    };
    for expected in expected_stages {
        assert_eq!(stages.recv().await, Some(*expected));
    }
    assert!(stages.try_recv().is_err());
    assert!(application.latest_frame.latest().is_none());
    if !matches!(origin, ShutdownOrigin::Home) {
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Released);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ImageAcquired);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ClockRead);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Converted);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Closed);
    }
    assert_eq!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Terminated
    );
    drop(application.runtime);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_without_active_camera_skips_stop_and_follows_strict_component_order() {
    shutdown_from(ShutdownOrigin::Home).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_with_edit_camera_follows_strict_cleanup_order() {
    shutdown_from(ShutdownOrigin::Edit).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_with_production_camera_follows_strict_cleanup_order() {
    shutdown_from(ShutdownOrigin::Production).await;
}

#[tokio::test]
async fn shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation() {
    for event_kind in 0..3 {
        let (_commands_tx, mut commands) = mpsc::channel(1);
        let (events_tx, mut events) = mpsc::unbounded_channel();
        let (_camera_tx, mut camera) = watch::channel(CameraActorProjection::Stopped);
        let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
        let snapshots = shutdown_snapshots(*camera.borrow(), &inspection.borrow());
        let mut waiters = Vec::new();
        let (release_tx, release_rx) = oneshot::channel::<()>();
        let mut confirmation = Box::pin(async move { release_rx.await.unwrap() });
        let presentation_frame = frame(event_kind + 1);
        let weak_frame = Arc::downgrade(&presentation_frame);
        let metadata = metadata(ModeSessionIdGenerator::new().next(), &presentation_frame);
        let event = match event_kind {
            0 => InspectionEvent::InspectionCompleted {
                presentation: completed(metadata, Arc::clone(&presentation_frame)),
            },
            1 => InspectionEvent::InspectionFailed {
                presentation: failed(metadata, Arc::clone(&presentation_frame)),
            },
            2 => InspectionEvent::InspectionTimedOut { metadata },
            _ => unreachable!(),
        };
        events_tx.send(event).unwrap();
        drop(presentation_frame);
        let waiter = tokio::spawn(async move {
            wait_without_deadline(
                &mut confirmation,
                &mut commands,
                &mut events,
                &mut camera,
                &mut inspection,
                &snapshots,
                &mut waiters,
                false,
            )
            .await;
        });
        tokio::task::yield_now().await;
        assert!(
            !waiter.is_finished(),
            "inspection event must not advance the shutdown stage"
        );
        while weak_frame.upgrade().is_some() {
            tokio::task::yield_now().await;
        }
        release_tx.send(()).unwrap();
        waiter.await.unwrap();
    }
}

async fn deadline_race(stage: &'static str, confirmation_first: bool) -> (bool, bool) {
    let (_commands_tx, mut commands) = mpsc::channel(1);
    let (_events_tx, mut events) = mpsc::unbounded_channel();
    let (_camera_tx, mut camera_projection) = watch::channel(CameraActorProjection::Stopped);
    let (_inspection_tx, mut inspection_projection) =
        watch::channel(InspectionActorProjection::Idle);
    let snapshots =
        shutdown_snapshots(*camera_projection.borrow(), &inspection_projection.borrow());
    let (completed_tx, completed_rx) = oneshot::channel();
    let mut waiters = vec![completed_tx];
    let task = tokio::spawn(async move {
        if confirmation_first {
            let mut confirmation = std::future::ready(());
            wait_with_deadline(
                &mut confirmation,
                std::time::Duration::ZERO,
                stage,
                &mut commands,
                &mut events,
                &mut camera_projection,
                &mut inspection_projection,
                &snapshots,
                &mut waiters,
                false,
            )
            .await;
            for waiter in waiters {
                let _ = waiter.send(ShutdownCompleted);
            }
        } else {
            let mut confirmation = std::future::pending::<()>();
            wait_with_deadline(
                &mut confirmation,
                std::time::Duration::ZERO,
                stage,
                &mut commands,
                &mut events,
                &mut camera_projection,
                &mut inspection_projection,
                &snapshots,
                &mut waiters,
                false,
            )
            .await;
        }
    });
    let panicked = task.await.unwrap_err().is_panic();
    (panicked, completed_rx.await.is_ok())
}

macro_rules! deadline_race_tests {
    ($confirmation:ident, $deadline:ident, $stage:literal) => {
        #[tokio::test]
        async fn $confirmation() {
            let (_commands_tx, mut commands) = mpsc::channel(1);
            let (_events_tx, mut events) = mpsc::unbounded_channel();
            let (_camera_tx, mut camera) = watch::channel(CameraActorProjection::Stopped);
            let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
            let snapshots = shutdown_snapshots(*camera.borrow(), &inspection.borrow());
            let mut waiters = Vec::new();
            let mut confirmation = std::future::ready(());
            wait_with_deadline(
                &mut confirmation,
                std::time::Duration::ZERO,
                $stage,
                &mut commands,
                &mut events,
                &mut camera,
                &mut inspection,
                &snapshots,
                &mut waiters,
                false,
            )
            .await;
        }

        #[tokio::test]
        async fn $deadline() {
            let (panicked, shutdown_succeeded) = deadline_race($stage, false).await;
            assert!(panicked, "deadline-first App Controller task must panic");
            assert!(
                !shutdown_succeeded,
                "fatal shutdown must not complete its waiter"
            );
        }
    };
}

deadline_race_tests!(
    camera_confirmation_precedes_deadline_deterministically,
    camera_deadline_precedes_confirmation_panics_without_completion,
    "camera stop"
);
deadline_race_tests!(
    worker_confirmation_precedes_deadline_deterministically,
    worker_deadline_precedes_confirmation_panics_without_completion,
    "inspection worker close"
);
deadline_race_tests!(
    actor_confirmation_precedes_deadline_deterministically,
    actor_deadline_precedes_confirmation_panics_without_completion,
    "inspection actor close"
);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_stays_fifo_queued_behind_in_flight_scheme_manager_command() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )))
    .with_load_gate(Arc::clone(&gate));
    let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
    app.wait_until_running().await;
    let (enter_respond, entering) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::EnterProductionMode {
            path: PathBuf::from("missing.json"),
            camera_device_id: "camera-0".into(),
            respond: enter_respond,
        })
        .await
        .unwrap();
    app.snapshots.changed().await.unwrap();
    let (shutdown_respond, mut shutdown) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::Shutdown(shutdown_respond))
        .await
        .unwrap();
    assert!(matches!(
        shutdown.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert_eq!(
        app.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Running
    );
    gate.add_permits(1);
    assert!(matches!(
        entering.await.unwrap(),
        EnterProductionModeResponse::ConfigLoadFailed { .. }
    ));
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(shutdown.await.is_err());
    barrier.release();
    camera.completion.abort();
}
