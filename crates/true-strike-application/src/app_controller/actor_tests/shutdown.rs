use super::super::shutdown::{wait_with_deadline, wait_without_deadline};
use super::*;

fn shutdown_snapshots(
    camera: CameraStatus,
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

#[tokio::test]
async fn shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation() {
    for event_kind in 0..3 {
        let (_commands_tx, mut commands) = mpsc::channel(1);
        let (events_tx, mut events) = mpsc::unbounded_channel();
        let (_camera_tx, mut camera) = watch::channel(CameraProjection::default());
        let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
        let snapshots = shutdown_snapshots(camera.borrow().channels.clone(), &inspection.borrow());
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
    let (_camera_tx, mut camera_projection) = watch::channel(CameraProjection::default());
    let (_inspection_tx, mut inspection_projection) =
        watch::channel(InspectionActorProjection::Idle);
    let snapshots = shutdown_snapshots(
        camera_projection.borrow().channels.clone(),
        &inspection_projection.borrow(),
    );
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
            let (_camera_tx, mut camera) = watch::channel(CameraProjection::default());
            let (_inspection_tx, mut inspection) = watch::channel(InspectionActorProjection::Idle);
            let snapshots =
                shutdown_snapshots(camera.borrow().channels.clone(), &inspection.borrow());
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
            pairing_id: app
                .client
                .pair(PairingSource::Production("missing.json".into()))
                .await,
            assignments: online(main_bindings()),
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
