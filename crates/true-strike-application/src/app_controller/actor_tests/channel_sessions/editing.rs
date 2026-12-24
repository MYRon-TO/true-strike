use super::*;
use crate::{application::editing::EditRequest, domain::id::StageId, scheme::NormalizedRoi};

pub(super) struct MeasureColor;
impl ColorExtraction for MeasureColor {
    fn measure(&self, frame: &Frame, roi: NormalizedRoi) -> ColorMeasurementOutcome {
        crate::scheme::operators::color_measurement::measure_roi_color(frame, roi, None)
    }
}

pub(super) struct ExtractShape;
impl ShapeExtraction for ExtractShape {
    fn extract(
        &self,
        _: &Frame,
        _: NormalizedRoi,
        _: crate::shape::preprocess::EdgeThresholds,
    ) -> crate::shape::preprocess::ExtractionOutcome {
        crate::shape::preprocess::ExtractionOutcome::Completed(shape_extraction::extraction())
    }
}

fn capture(
    factory: &MultiDeviceFakeFactory,
    device: &str,
    rgb: [u8; 3],
    gate: &FakeBarrier,
) -> Receiver<FakeReceipt> {
    factory.push_controlled_script(
        device,
        [
            FakeCaptureStep::Image(FakeSourceImage {
                bytes: rgb.into(),
                ..terminal_camera_image()
            }),
            FakeCaptureStep::Block(gate.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        None,
        None,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn extraction_follows_stage_or_explicit_channel_and_rejects_cross_channel_confirmation() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let stop = FakeBarrier::new();
    let red = capture(&factory, "a", [255, 0, 0], &stop);
    let green = capture(&factory, "b", [0, 255, 0], &stop);
    let (mut app, reader) = start(Arc::new(factory)).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), color_extraction::COLOR_STAGE).unwrap();
    let session = enter_edit::enter(&app.client, file.path()).await;
    let other = ChannelId::new("other").unwrap();
    assert_eq!(
        app.client
            .edit_draft(
                0,
                EditRequest::InsertChannel {
                    channel_id: other.clone(),
                    display_name: "Main".into(),
                    before_channel_id: Some(main_channel()),
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    let stage = StageId::new("color").unwrap();
    assert_eq!(
        app.client
            .pair_edit(session, 1, vec![binding("main", "b")], &["other"])
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(vec![binding("main", "b")])
    );
    wait(&green, FakeReceipt::Blocking);
    let ExtractColorTargetResponse::Candidate(first) =
        app.client.extract_color_target(1, stage.clone()).await
    else {
        panic!()
    };
    assert_eq!(first.channel_id(), &main_channel());
    assert_eq!(first.target_h_deg, 120.0);
    // A local new-stage ID is not authority to overwrite an existing stage.
    let ExtractColorTargetResponse::Candidate(collision) = app
        .client
        .extract_color_target_from(
            1,
            ColorExtractionSource::NewStage {
                channel_id: main_channel(),
                stage_id: stage.clone(),
                roi: first.source_roi,
            },
        )
        .await
    else {
        panic!()
    };
    assert!(matches!(
        app.client
            .edit_draft(
                1,
                EditRequest::ConfirmColor {
                    channel_id: main_channel(),
                    token: collision.token().clone()
                }
            )
            .await,
        ModifyDraftResponse::ConfigInvalid { .. }
    ));
    let source = ColorExtractionSource::NewStage {
        channel_id: other.clone(),
        stage_id: StageId::new("new").unwrap(),
        roi: first.source_roi,
    };
    assert_eq!(
        app.client
            .extract_color_target_from(1, source.clone())
            .await,
        ExtractColorTargetResponse::NoFrame
    );
    assert_eq!(
        app.client
            .pair_edit(
                session,
                1,
                vec![binding("other", "a"), binding("main", "b")],
                &[]
            )
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(vec![
            binding("other", "a"),
            binding("main", "b")
        ])
    );
    wait(&red, FakeReceipt::Blocking);
    let ExtractColorTargetResponse::Candidate(second) =
        app.client.extract_color_target_from(1, source).await
    else {
        panic!()
    };
    assert_eq!(second.channel_id(), &other);
    assert_eq!(second.target_h_deg, 0.0);
    let ExtractShapeTemplateResponse::Candidate(shape) = app
        .client
        .extract_shape_template(
            1,
            ShapeExtractionSource::NewStage {
                channel_id: other.clone(),
                search_roi: first.source_roi,
                preprocessing: ShapePreprocessing {
                    low_threshold: 40,
                    high_threshold: 80,
                },
            },
        )
        .await
    else {
        panic!()
    };
    assert_eq!(shape.channel_id(), &other);
    assert!(Arc::ptr_eq(
        shape.source_frame(),
        &reader.latest(&other).unwrap()
    ));
    let ExtractColorTargetResponse::Candidate(current) =
        app.client.extract_color_target(1, stage).await
    else {
        panic!()
    };
    for (channel_id, token) in [
        (other.clone(), current.token()),
        (main_channel(), first.token()),
    ] {
        assert!(matches!(
            app.client
                .edit_draft(
                    1,
                    EditRequest::ConfirmColor {
                        channel_id,
                        token: token.clone()
                    }
                )
                .await,
            ModifyDraftResponse::ConfigInvalid { .. }
        ));
    }
    assert_eq!(
        app.client
            .edit_draft(
                1,
                EditRequest::ConfirmColor {
                    channel_id: main_channel(),
                    token: current.token().clone()
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(2)
    );
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!()
        };
        assert_eq!(edit.draft.channels[0].channel_id, other);
        assert!(edit.draft.channels[0].stages.is_empty());
        assert_eq!(
            crate::builtin_operators::color_mean_match::parse_validated(
                &edit.draft.channels[1].stages[0].parameters
            )
            .target
            .h_deg,
            120.0
        );
    }
    return_home_after_camera_stop_boundary(&mut app, &stop).await;
    app.client.shutdown().await;
    app.completion.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn channel_removal_waits_for_stop_and_recreation_has_no_frame_or_candidate() {
    for raw in [false, true] {
        let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
        let factory = Arc::new(factory);
        let keep = FakeBarrier::new();
        let remove = FakeBarrier::new();
        let left = capture(&factory, "a", [255, 0, 0], &keep);
        let right = factory.push_controlled_script(
            "b",
            [
                FakeCaptureStep::Image(terminal_camera_image()),
                FakeCaptureStep::Block(remove.clone()),
                FakeCaptureStep::Fail,
            ],
            None,
            None,
        );
        let (mut app, reader) = start(factory.clone()).await;
        let file = scheme(&["main", "other"]);
        let session = enter_edit::enter(&app.client, file.path()).await;
        assert!(matches!(
            app.client
                .pair_edit(
                    session,
                    0,
                    vec![binding("main", "a"), binding("other", "b")],
                    &[]
                )
                .await,
            ApplyEditBindingsResponse::EditBindingsApplied(_)
        ));
        wait(&left, FakeReceipt::Blocking);
        wait(&right, FakeReceipt::Blocking);
        let other = ChannelId::new("other").unwrap();
        let pinned = reader.latest(&main_channel()).unwrap();
        assert_eq!(
            app.client
                .edit_draft(
                    0,
                    EditRequest::MoveChannel {
                        channel_id: other.clone(),
                        before_channel_id: Some(main_channel())
                    }
                )
                .await,
            ModifyDraftResponse::DraftModified(1)
        );
        assert_eq!(
            app.client
                .edit_draft(
                    1,
                    EditRequest::SetChannelDisplayName {
                        channel_id: other.clone(),
                        display_name: "Other".into()
                    }
                )
                .await,
            ModifyDraftResponse::DraftModified(2)
        );
        assert_eq!(
            app.client
                .edit_draft(1, EditRequest::RemoveChannel(other.clone()))
                .await,
            ModifyDraftResponse::DraftVersionConflict {
                expected: 1,
                actual: 2
            }
        );
        let source = ColorExtractionSource::NewStage {
            channel_id: other.clone(),
            stage_id: StageId::new("new").unwrap(),
            roi: NormalizedRoi {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
        };
        let ExtractColorTargetResponse::Candidate(candidate) = app
            .client
            .extract_color_target_from(2, source.clone())
            .await
        else {
            panic!()
        };
        let pairing = app.client.pair(PairingSource::Edit(session)).await;
        let StartDevicePreviewResponse::PreviewStarted(capture) =
            app.client.start_device_preview(pairing, "b".into()).await
        else {
            panic!()
        };
        assert!(reader.latest_for_preview(pairing, "b", capture).is_some());
        let client = app.client.clone();
        let id = other.clone();
        let response = tokio::spawn(async move {
            if raw {
                client
                    .modify_draft(2, DraftMutation::RemoveChannel(id))
                    .await
            } else {
                client.edit_draft(2, EditRequest::RemoveChannel(id)).await
            }
        });
        {
            let pending = app
                .snapshots
                .wait_for(
                    |s| matches!(&s.screen, Screen::Edit(edit) if edit.draft.draft_version == 3),
                )
                .await
                .unwrap();
            assert!(matches!(
                pending.command_status,
                CommandStatus::Executing { .. }
            ));
            assert!(
                matches!(&pending.screen, Screen::Edit(edit) if edit.draft.channels.len() == 1)
            );
            assert!(!pending.camera_status.contains_key(&other));
            assert!(
                !pending
                    .pairing_status
                    .as_ref()
                    .unwrap()
                    .previews
                    .contains_key("b")
            );
            assert!(reader.latest(&other).is_none());
            assert!(reader.latest_for_preview(pairing, "b", capture).is_none());
            assert!(reader.latest_for_capture(capture).is_none());
            assert!(!response.is_finished());
        }
        remove.release();
        assert_eq!(
            response.await.unwrap(),
            ModifyDraftResponse::DraftModified(3)
        );
        assert!(!app.snapshots.borrow().camera_status.contains_key(&other));
        assert_eq!(factory.counters().2, 1);
        assert_eq!(
            app.client.cancel_pairing(pairing).await,
            CancelPairingResponse::PairingCancelled
        );
        assert_eq!(
            app.client
                .edit_draft(
                    3,
                    EditRequest::InsertChannel {
                        channel_id: other.clone(),
                        display_name: "Other".into(),
                        before_channel_id: None
                    }
                )
                .await,
            ModifyDraftResponse::DraftModified(4)
        );
        assert!(reader.latest(&other).is_none());
        assert!(Arc::ptr_eq(
            &pinned,
            &reader.latest(&main_channel()).unwrap()
        ));
        assert!(
            app.client
                .confirm_color_for_insert(crate::application::authoring::ConfirmAuthoring::new(
                    candidate.token().clone()
                ))
                .await
                .is_err()
        );
        assert_eq!(
            app.client.extract_color_target_from(4, source).await,
            ExtractColorTargetResponse::NoFrame
        );
        return_home_after_camera_stop_boundary(&mut app, &keep).await;
        assert_eq!(factory.counters(), (2, 2, 0));
        app.client.shutdown().await;
        app.completion.await.unwrap();
    }
}
