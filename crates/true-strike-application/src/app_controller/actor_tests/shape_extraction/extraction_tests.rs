use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_stage_round_trip_preserves_exact_candidate_source_metadata_and_data() {
    let expected = extraction();
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            Arc::new(SharedColorExtraction),
            Arc::new(FixedShapeExtraction(ExtractionOutcome::Completed(
                expected.clone(),
            ))),
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let session = enter_edit::enter_with_camera(&app.client, file.path()).await;
    let source = frame(42);
    let source_id = source.frame_id();
    writer.publish(Arc::clone(&source));
    let response = app
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
                search_roi: roi(),
                preprocessing: preprocessing(),
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.channel_id(), &main_channel());
    assert_eq!(candidate.token().mode_session_id(), session);
    assert_eq!(candidate.token().draft_version(), 0);
    assert_eq!(candidate.token().frame_id(), source_id);
    assert!(Arc::ptr_eq(&candidate.source_frame, &source));
    assert_eq!(candidate.token().stage_id(), None);
    assert_eq!(candidate.search_roi, roi());
    assert_eq!(candidate.preprocessing, preprocessing());
    assert_eq!(candidate.template, expected.template);
    assert_eq!(
        candidate.preview.bounds.min_x,
        u32::from(expected.template_bounds.min_x)
    );
    assert_eq!(candidate.preview.edge_count, expected.edge_count);
    assert_eq!(candidate.preview.edge_density, expected.edge_density);
    assert_eq!(candidate.preview.raw_edge_count, expected.raw_edge_count);
    assert_eq!(
        candidate.preview.border_filtered_edge_count,
        expected.border_filtered_edge_count
    );
    assert_eq!(
        candidate.preview.border_filtered_edge_ratio,
        expected.border_filtered_edge_ratio
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initial_guards_are_strictly_ordered_before_frame_access() {
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let invalid = ShapeExtractionSource::NewStage {
        channel_id: main_channel(),
        search_roi: NormalizedRoi {
            x: -1.0,
            y: 0.0,
            width: 0.0,
            height: 1.0,
        },
        preprocessing: ShapePreprocessing {
            low_threshold: 200,
            high_threshold: 100,
        },
    };
    assert!(matches!(
        app.client.extract_shape_template(99, invalid.clone()).await,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter_with_camera(&app.client, file.path()).await;
    assert!(matches!(
        app.client.extract_shape_template(99, invalid.clone()).await,
        ExtractShapeTemplateResponse::DraftVersionConflict { .. }
    ));
    assert_eq!(
        app.client.extract_shape_template(0, invalid).await,
        ExtractShapeTemplateResponse::InvalidRoi
    );
    let thresholds_only = ShapeExtractionSource::NewStage {
        channel_id: main_channel(),
        search_roi: roi(),
        preprocessing: ShapePreprocessing {
            low_threshold: 200,
            high_threshold: 100,
        },
    };
    assert_eq!(
        app.client.extract_shape_template(0, thresholds_only).await,
        ExtractShapeTemplateResponse::InvalidThresholds
    );
    writer.publish(frame(1));
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_stage_success_uses_explicit_roi_and_thresholds() {
    let mut descriptor = crate::scheme::operators::color_mean_match::descriptor();
    descriptor.config.operator_id =
        crate::domain::id::OperatorId::new("shape_template_match").unwrap();
    for error in &mut descriptor.parameter_error_codes {
        error.code = error.code.replace(
            "operator.color_mean_match.",
            "operator.shape_template_match.",
        );
    }
    let manager = SchemeManager::from_registry(Arc::new(OperatorRegistry::new(
        vec![descriptor],
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    )));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let shape = Arc::new(RecordingShapeExtraction {
        calls: Arc::clone(&calls),
    });
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(manager, Arc::new(SharedColorExtraction), shape);
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), SHAPE_STAGE).unwrap();
    enter_edit::enter_with_camera(&app.client, file.path()).await;
    writer.publish(frame(3));
    let response = app
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::ExistingStage {
                stage_id: crate::domain::id::StageId::new("shape").unwrap(),
                search_roi: roi(),
                preprocessing: preprocessing(),
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.channel_id(), &main_channel());
    assert_eq!(candidate.token().stage_id().unwrap().as_str(), "shape");
    assert_eq!(candidate.search_roi, roi());
    assert_eq!(candidate.preprocessing, preprocessing());
    assert_eq!(
        *calls.lock().unwrap(),
        vec![(roi(), EdgeThresholds { low: 40, high: 80 })]
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn blocked_extraction_pins_frame_processes_events_preserves_fifo_and_state() {
    let (shape, gate) = controlled(false);
    let (mut app, camera, barrier, writer, _inspection, projection, events) =
        recording_controller_with_shape(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let session = enter_edit::enter_with_camera(&app.client, file.path()).await;
    let source = frame(55);
    let weak = Arc::downgrade(&source);
    let source_id = source.frame_id();
    writer.publish(source);
    let before_file = std::fs::read(file.path()).unwrap();
    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: main_channel(),
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Executing {
            operation: ForegroundOperation::ExtractingShapeTemplate,
            ..
        }
    ));
    let event_frame = frame(9);
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed(metadata(session, &event_frame), event_frame),
        })
        .unwrap();
    projection
        .send(InspectionActorProjection::Running(metadata(
            session,
            &frame(7),
        )))
        .unwrap();
    loop {
        if matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Edit(edit) if edit.presentation.is_some())
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    let waiting_state = format!("{:?}", app.snapshots.borrow().screen);
    let (respond, mut queued) = oneshot::channel();
    app.client
        .mailbox
        .send(Command::ModifyDraft {
            expected_draft_version: 99,
            input: crate::app_controller::actor::editing::DraftInput::Mutation(
                DraftMutation::SetName("must-not-apply".into()),
            ),
            respond,
        })
        .await
        .unwrap();
    assert!(matches!(
        queued.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    writer.publish(frame(200));
    gate.release();
    assert!(matches!(
        queued.await.unwrap(),
        ModifyDraftResponse::DraftVersionConflict {
            expected: 99,
            actual: 0
        }
    ));
    let response = request.await.unwrap();
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert_eq!(candidate.token().frame_id(), source_id);
    assert!(matches!(
        app.snapshots.borrow().command_status,
        CommandStatus::Idle
    ));
    assert_eq!(
        format!("{:?}", app.snapshots.borrow().screen),
        waiting_state
    );
    assert_eq!(std::fs::read(file.path()).unwrap(), before_file);
    drop(candidate);
    assert!(weak.upgrade().is_none());
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shutdown_queues_behind_blocked_shape_extraction() {
    let (shape, gate) = controlled(false);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter_with_camera(&app.client, file.path()).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let extraction = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: main_channel(),
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    let client = app.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
    tokio::task::yield_now().await;
    assert!(!shutdown.is_finished());
    gate.release();
    assert!(matches!(
        extraction.await.unwrap(),
        ExtractShapeTemplateResponse::Candidate(_)
    ));
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(shutdown.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_shape_extraction_panic_is_driver_fatal() {
    let (shape, gate) = controlled(true);
    let (mut app, camera, barrier, writer, _inspection, _projection, _events) =
        recording_controller_with_shape(
            SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
                crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
            ))),
            Arc::new(SharedColorExtraction),
            shape,
        );
    app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    enter_edit::enter_with_camera(&app.client, file.path()).await;
    writer.publish(frame(1));
    let client = app.client.clone();
    let request = tokio::spawn(async move {
        client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: main_channel(),
                    search_roi: roi(),
                    preprocessing: preprocessing(),
                },
            )
            .await
    });
    gate.wait_started().await;
    gate.release();
    assert!(app.completion.await.unwrap_err().is_panic());
    assert!(request.await.unwrap_err().is_panic());
    barrier.release();
    camera.completion.abort();
}
