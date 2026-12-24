use super::*;
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn executing_idle_response_order_and_increasing_sequences() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )))
    .with_load_gate(Arc::clone(&gate));
    let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
    app.wait_until_running().await;
    let id = app
        .client
        .pair(PairingSource::Production("missing-one.json".into()))
        .await;
    app.snapshots.borrow_and_update();

    let client = app.client.clone();
    let response = tokio::spawn(async move {
        client
            .enter_production_mode("missing-one.json".into(), id, online(main_bindings()))
            .await
    });
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            )
        })
        .await
        .unwrap();
    let first = match app.snapshots.borrow_and_update().command_status {
        CommandStatus::Executing { command_seq, .. } => command_seq,
        status => panic!("expected Executing, got {status:?}"),
    };
    gate.add_permits(1);
    assert!(matches!(
        response.await.unwrap(),
        EnterProductionModeResponse::ConfigLoadFailed { .. }
    ));
    assert_eq!(
        app.snapshots.borrow_and_update().command_status,
        CommandStatus::Idle
    );

    let client = app.client.clone();
    let response = tokio::spawn(async move {
        client
            .enter_production_mode("missing-one.json".into(), id, online(main_bindings()))
            .await
    });
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            )
        })
        .await
        .unwrap();
    let second = match app.snapshots.borrow_and_update().command_status {
        CommandStatus::Executing { command_seq, .. } => command_seq,
        status => panic!("expected Executing, got {status:?}"),
    };
    assert!(second > first);
    gate.add_permits(1);
    assert!(matches!(
        response.await.unwrap(),
        EnterProductionModeResponse::ConfigLoadFailed { .. }
    ));
    assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unfinished_command_prevents_fifo_successor_from_starting() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )))
    .with_load_gate(Arc::clone(&gate));
    let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
    app.wait_until_running().await;
    let id = app
        .client
        .pair(PairingSource::Production("scheme.json".into()))
        .await;
    app.snapshots.borrow_and_update();
    let client = app.client.clone();
    let current = tokio::spawn(async move {
        client
            .enter_production_mode("scheme.json".into(), id, online(main_bindings()))
            .await
    });
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            )
        })
        .await
        .unwrap();
    let client = app.client.clone();
    let queued = tokio::spawn(async move { client.return_home().await });
    tokio::task::yield_now().await;
    assert!(!current.is_finished());
    assert!(!queued.is_finished());
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Executing {
            operation: ForegroundOperation::EnteringProductionMode,
            ..
        }
    ));
    current.abort();
    queued.abort();
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test]
async fn extraction_client_sends_one_typed_command_and_receives_one_response() {
    let (mailbox, mut commands) = mpsc::channel(1);
    let client = AppControllerClient { mailbox };
    let stage_id = crate::domain::id::StageId::new("color").unwrap();
    let requested_stage = stage_id.clone();

    let request =
        tokio::spawn(async move { client.extract_color_target(7, requested_stage).await });
    let command = commands.recv().await.unwrap();
    assert_eq!(
        operation(&command),
        ForegroundOperation::ExtractingColorTarget
    );
    match command {
        Command::ExtractColorTarget {
            expected_draft_version,
            source:
                ColorExtractionSource::ExistingStage {
                    stage_id: actual_stage,
                },
            respond,
        } => {
            assert_eq!(expected_draft_version, 7);
            assert_eq!(actual_stage, stage_id);
            respond.send(ExtractColorTargetResponse::NoFrame).unwrap();
        }
        _ => panic!("expected ExtractColorTarget command"),
    }
    assert_eq!(request.await.unwrap(), ExtractColorTargetResponse::NoFrame);
    assert!(commands.try_recv().is_err());
}

#[test]
fn color_candidate_keeps_its_frame_alive_independently() {
    let source_frame = frame(23);
    let weak = Arc::downgrade(&source_frame);
    let candidate = crate::app_controller::message::ColorTargetCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            4,
            main_channel(),
            source_frame.frame_id(),
            crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
            Some(crate::domain::id::StageId::new("color").unwrap()),
        ),
        crate::scheme::NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        Arc::clone(&source_frame),
        23.0,
        23.0,
        23.0,
        0.0,
        0.0,
        23.0 / 255.0,
        1,
    );

    drop(source_frame);
    assert!(weak.upgrade().is_some());
    assert_eq!(
        candidate.source_frame.frame_id(),
        candidate.token().frame_id()
    );
    drop(candidate);
    assert!(weak.upgrade().is_none());
}
