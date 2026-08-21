        use super::*;
        use super::super::driver::{wait_with_deadline, wait_without_deadline};


        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_is_unique_rejects_commands_and_terminates_after_components_close() {
            let barrier = FakeBarrier::new();
            let (factory, _) = FakeCameraFactory::scripted(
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
                crate::lifecycle::start_application_with_camera_factory(Arc::new(factory)).await;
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
                    .enter_edit_mode(PathBuf::from("ignored"))
                    .await,
                EnterEditModeResponse::ShuttingDown
            );
            assert_eq!(
                application
                    .client
                    .enter_production_mode(PathBuf::from("ignored"))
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
            let barrier = FakeBarrier::new();
            let (factory, _) = FakeCameraFactory::scripted(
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
                crate::lifecycle::start_application_with_camera_factory(Arc::new(factory)).await;
            let config = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(config.path(), VALID_EMPTY).unwrap();
            match origin {
                ShutdownOrigin::Home => {}
                ShutdownOrigin::Edit => assert!(matches!(
                    application
                        .client
                        .enter_edit_mode(config.path().into())
                        .await,
                    EnterEditModeResponse::EnteredEditMode(_)
                )),
                ShutdownOrigin::Production => assert!(matches!(
                    application
                        .client
                        .enter_production_mode(config.path().into())
                        .await,
                    EnterProductionModeResponse::EnteredProductionMode(_)
                )),
            }
            let client = application.client.clone();
            let completed = tokio::spawn(async move { client.shutdown().await });
            application
                .snapshots
                .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::ShuttingDown)
                .await
                .expect("shutdown snapshot sender closed");
            assert!(matches!(
                application.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Unavailable
            ));
            barrier.release();
            assert_eq!(completed.await.unwrap(), ShutdownCompleted);
            assert_eq!(
                application.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Terminated
            );
            drop(application.runtime);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_home() {
            shutdown_from(ShutdownOrigin::Home).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_edit_mode() {
            shutdown_from(ShutdownOrigin::Edit).await;
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn shutdown_can_start_from_production_mode() {
            shutdown_from(ShutdownOrigin::Production).await;
        }

        #[tokio::test]
        async fn shutdown_wait_boundary_discards_late_inspection_events() {
            let (_commands_tx, mut commands) = mpsc::channel(1);
            let (events_tx, mut events) = mpsc::unbounded_channel();
            let (_camera_tx, mut camera) = watch::channel(CameraActorProjection::Stopped);
            let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
            let mut waiters = Vec::new();
            let (release_tx, release_rx) = oneshot::channel::<()>();
            let mut confirmation = Box::pin(async move { release_rx.await.unwrap() });
            let presentation_frame = frame(1);
            let weak_frame = Arc::downgrade(&presentation_frame);
            let metadata = metadata(ModeSessionIdGenerator::new().next(), &presentation_frame);
            events_tx
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata, Arc::clone(&presentation_frame)),
                })
                .unwrap();
            drop(presentation_frame);
            let waiter = tokio::spawn(async move {
                wait_without_deadline(
                    &mut confirmation,
                    &mut commands,
                    &mut events,
                    &mut camera,
                    &mut inspection,
                    &mut waiters,
                    false,
                )
                .await;
            });
            while weak_frame.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
            release_tx.send(()).unwrap();
            waiter.await.unwrap();
        }

        async fn deadline_race(stage: &'static str, confirmation_first: bool) -> (bool, bool) {
            let (_commands_tx, mut commands) = mpsc::channel(1);
            let (_events_tx, mut events) = mpsc::unbounded_channel();
            let (_camera_tx, mut camera_projection) =
                watch::channel(CameraActorProjection::Stopped);
            let (_inspection_tx, mut inspection_projection) =
                watch::channel(InspectionActorProjection::Idle);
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
                    let (_inspection_tx, mut inspection) =
                        watch::channel(InspectionActorProjection::Idle);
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
