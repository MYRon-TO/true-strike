use super::*;
use crate::app_controller::snapshot::{InspectionStatus, Screen};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn events_are_processed_and_successor_stays_queued_while_loading() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )))
    .with_load_gate(Arc::clone(&gate));
    let (mut app, camera, barrier, projection, events) = controller_with_manager(manager);
    app.wait_until_running().await;
    let id = app
        .client
        .pair(PairingSource::Production("missing.json".into()))
        .await;

    let client = app.client.clone();
    let entering = tokio::spawn(async move {
        client
            .enter_production_mode("missing.json".into(), id, online(main_bindings()))
            .await
    });
    let timeout = std::time::Duration::from_secs(5);
    let loading = tokio::time::timeout(
        timeout,
        app.snapshots.wait_for(|snapshot| {
            matches!(
                snapshot.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            )
        }),
    )
    .await
    .expect("production loading did not start")
    .unwrap()
    .command_status;
    let client = app.client.clone();
    let queued = tokio::spawn(async move { client.return_home().await });

    let metadata = crate::inspection::message::InspectionMetadata::new(
        crate::domain::id::InspectionIdGenerator::new().next(),
        crate::domain::id::ModeSessionIdGenerator::new().next(),
        crate::inspection::message::InspectionKind::Production,
        InspectionScope::Workpiece,
        [(
            main_channel(),
            crate::domain::id::FrameIdGenerator::new().next(),
        )]
        .into(),
        crate::domain::id::SchemeId::new("scheme").unwrap(),
        1,
        crate::domain::time::UtcTimestamp::new(1, 0).unwrap(),
    );
    events
        .send(InspectionEvent::InspectionTimedOut {
            metadata: metadata.clone(),
        })
        .unwrap();
    // A filtered timeout intentionally publishes no snapshot. Drive an independently
    // observable projection change to prove the owner remained responsive while loading.
    projection
        .send(InspectionActorProjection::Running(metadata.clone()))
        .unwrap();
    {
        let snapshot = tokio::time::timeout(
            timeout,
            app.snapshots.wait_for(|snapshot| {
                matches!(
                    &snapshot.inspection_status,
                    InspectionStatus::BusyWithPreviousSession { metadata: observed, .. }
                        if observed == &metadata
                )
            }),
        )
        .await
        .expect("inspection projection was not processed while loading")
        .unwrap();
        assert_eq!(snapshot.command_status, loading);
        assert!(matches!(snapshot.screen, Screen::Home));
        assert!(!queued.is_finished());
    }

    gate.add_permits(1);
    assert!(matches!(
        entering.await.unwrap(),
        EnterProductionModeResponse::ConfigLoadFailed { .. }
    ));
    assert_eq!(queued.await.unwrap(), ReturnHomeResponse::ReturnedHome);

    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scheme_manager_wait_task_panic_is_driver_fatal() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    gate.close();
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )))
    .with_load_gate(gate);
    let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
    app.wait_until_running().await;

    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .pair_production(PathBuf::from("unused.json"), main_bindings())
            .await
    });
    let driver_error = app.completion.await.expect_err("driver must fail fatally");
    assert!(driver_error.is_panic());
    assert!(request.await.unwrap_err().is_panic());

    barrier.release();
    camera.completion.abort();
}
