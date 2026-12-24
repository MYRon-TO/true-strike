use super::{marked::*, *};
use true_strike::{
    app_controller::message::{
        CameraUnavailable, CameraUnavailableReason, ListSchemeChannelsResponse,
        StartDevicePreviewResponse,
    },
    application::runtime::ApplicationPort,
    camera::{
        CameraActorProjection, CameraStopReason,
        fake::{FakeBarrier, FakeCaptureStep},
    },
    inspection::{
        message::InspectionMetadata,
        result::{InspectionDecision, ScopeResult, StageOutputValue},
    },
};

const RED: [u8; 3] = [255, 0, 0];
const BLACK: [u8; 3] = [0, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

async fn accept(app: &ApplicationPort) -> InspectionMetadata {
    let response = app.client.start_production_inspection().await;
    let StartProductionInspectionResponse::InspectionAccepted(metadata) = response else {
        panic!("inspection rejected: {response:?}")
    };
    metadata
}

async fn check_result(
    app: &mut ApplicationPort,
    metadata: InspectionMetadata,
    pixels: [[u8; 3]; 2],
    expected: InspectionDecision,
) {
    let ready = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        app.snapshots.wait_for(|s| {
            matches!(&s.screen, Screen::Production(p)
            if p.presentation.as_ref().is_some_and(|r| r.metadata() == &metadata))
        }),
    )
    .await
    .expect("accepted inspection did not produce a matching result")
    .unwrap();
    let Screen::Production(production) = &ready.screen else {
        unreachable!()
    };
    let result = production.presentation.as_ref().unwrap();
    assert_eq!(&result.frame_set().frame_ids(), metadata.frame_ids());
    assert_eq!(metadata.frame_ids().len(), 2);
    let InspectionPresentationOutcome::Completed(output) = result.outcome() else {
        panic!("unexpected outcome: {:?}", result.outcome())
    };
    assert_eq!(output.scope_result, ScopeResult::Workpiece(expected));
    assert_eq!(output.channels.len(), 2);
    for (index, name) in ["left", "right"].into_iter().enumerate() {
        let channel = &output.channels[index];
        assert_eq!(channel.channel_id.as_str(), name);
        let frame = result.frame_set().get(&channel.channel_id).unwrap();
        assert_eq!(frame.image().pixel(0, 0), Some(pixels[index]));
        let [stage] = channel.stage_outputs.as_slice() else {
            panic!("expected one mark per channel")
        };
        let identity = &result.stage_identities()[index];
        assert_eq!(identity.channel_id(), &channel.channel_id);
        assert_eq!(identity.display_name(), "标记");
        assert_eq!(identity.stage_id(), &stage.stage_id);
        assert_eq!(stage.stage_id.as_str(), format!("{name}_mark"));
        let matched = stage
            .output
            .fields
            .iter()
            .find(|field| field.field_id.as_str() == "matched")
            .unwrap();
        assert_eq!(
            matched.value,
            StageOutputValue::Bool(pixels[index] == GREEN)
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_named_devices_are_reselected_and_results_follow_the_session_pairing() {
    let factory = factory();
    let mut app = start_application_with_camera_factory(factory.clone()).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_owned();
    std::fs::write(&path, PRODUCT).unwrap();
    let ListSchemeChannelsResponse::SchemeChannels(channels) =
        app.client.list_scheme_channels(path.clone()).await
    else {
        panic!("channel query failed")
    };
    assert_eq!(
        channels
            .iter()
            .map(|c| (c.channel_id.as_str(), c.display_name.as_str()))
            .collect::<Vec<_>>(),
        [("left", "左端"), ("right", "右端")]
    );
    let BeginPairingResponse::PairingStarted {
        pairing_id,
        devices,
    } = app
        .client
        .begin_pairing(PairingSource::Production(path.clone()))
        .await
    else {
        panic!("enumeration failed")
    };
    assert_eq!(devices[0].display_name, devices[1].display_name);
    assert_eq!(factory.counters(), (1, 0, 0));
    let a = &devices[1].device_id;
    let b = &devices[0].device_id;
    let sessions = [
        ([a, b], [GREEN, RED], [BLUE, BLACK]),
        ([b, a], [RED, GREEN], [BLACK, BLUE]),
    ];
    for (session, (pair, first_pixels, second_pixels)) in sessions.into_iter().enumerate() {
        let id = if session == 0 {
            pairing_id
        } else {
            pairing(&app, &path).await
        };
        assert!(matches!(
            app.client
                .enter_production_mode(path.clone(), id, vec![])
                .await,
            EnterProductionModeResponse::BindingInvalid(_)
        ));
        assert_eq!(factory.counters(), (session + 1, session * 2, 0));
        let stop = FakeBarrier::new();
        let advance = FakeBarrier::new();
        let scripts = [(a, GREEN, BLUE), (b, RED, BLACK)].map(|(device, first, next)| {
            factory.push_controlled_script(
                device,
                [
                    image(first),
                    FakeCaptureStep::Block(advance.clone()),
                    image(next),
                    FakeCaptureStep::Block(stop.clone()),
                    image(next),
                ],
                None,
                None,
            )
        });
        let choices = vec![
            binding("right", pair[1]).into(),
            binding("left", pair[0]).into(),
        ];
        assert!(matches!(
            app.client.start_device_preview(id, a.clone()).await,
            StartDevicePreviewResponse::PreviewStarted(_)
        ));
        assert!(matches!(
            app.client
                .enter_production_mode(path.clone(), id, choices)
                .await,
            EnterProductionModeResponse::EnteredProductionMode(_)
        ));
        for events in &scripts {
            wait_blocked(events);
        }
        let first = accept(&app).await;
        advance.release();
        for events in &scripts {
            wait_blocked(events);
        }
        let preview_ids = first
            .frame_ids()
            .iter()
            .map(|(channel, id)| {
                let latest = app.latest_frame.latest(channel).unwrap();
                assert_ne!(latest.frame_id(), *id);
                (channel.clone(), latest.frame_id())
            })
            .collect();
        check_result(&mut app, first, first_pixels, InspectionDecision::Pass).await;
        let second = accept(&app).await;
        assert_eq!(second.frame_ids(), &preview_ids);
        check_result(&mut app, second, second_pixels, InspectionDecision::Fail).await;
        return_home(&mut app, stop, 2).await;
        assert_eq!(factory.counters(), (session + 1, (session + 1) * 2, 0));
        assert_eq!(std::fs::read(&path).unwrap(), PRODUCT);
    }
    app.client.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_channel_is_required_and_interruption_does_not_retarget_accepted_input() {
    let factory = factory();
    let first = FakeBarrier::new();
    let interrupt = FakeBarrier::new();
    let stop = FakeBarrier::new();
    let left_events = factory.push_controlled_script(
        "a",
        [
            image(GREEN),
            FakeCaptureStep::Block(interrupt.clone()),
            image(BLUE),
            FakeCaptureStep::Block(stop.clone()),
            image(RED),
        ],
        None,
        None,
    );
    let right_events = factory.push_controlled_script(
        "b",
        [
            FakeCaptureStep::Block(first.clone()),
            image(RED),
            FakeCaptureStep::Block(interrupt.clone()),
            FakeCaptureStep::Fail,
        ],
        None,
        None,
    );
    let mut app = start_application_with_camera_factory(factory.clone()).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut config = decode(PRODUCT).unwrap();
    config.channels[1].stages.clear();
    config.decision_rule = DecisionRule::AlwaysFail;
    let registry =
        OperatorRegistry::formal(true_strike::config::INSPECTION_CANCELLATION_GRACE_PERIOD);
    std::fs::write(file.path(), encode(&config, &registry).unwrap()).unwrap();
    let left = binding("left", "a");
    let right = binding("right", "b");
    assert!(matches!(
        app.client
            .enter_production_mode(
                file.path().into(),
                pairing(&app, file.path()).await,
                vec![right.clone().into(), left.clone().into()]
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    wait_blocked(&left_events);
    wait_blocked(&right_events);
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame(right.channel_id.clone())
    );
    first.release();
    wait_blocked(&right_events);
    let metadata = accept(&app).await;
    interrupt.release();
    wait_blocked(&left_events);
    assert_eq!(
        app.latest_frame
            .latest(&left.channel_id)
            .unwrap()
            .image()
            .pixel(0, 0),
        Some(BLUE)
    );
    {
        let ready = app
            .snapshots
            .wait_for(|s| {
                matches!(
                    s.camera_status.get(&right.channel_id).map(|s| s.actor),
                    Some(CameraActorProjection::Stopped(
                        CameraStopReason::CaptureInterrupted
                    ))
                ) && matches!(&s.screen, Screen::Production(p) if p.presentation.is_some())
            })
            .await
            .unwrap();
        let Screen::Production(production) = &ready.screen else {
            unreachable!()
        };
        let result = production.presentation.as_ref().unwrap();
        assert_eq!(result.metadata(), &metadata);
        assert_eq!(&result.frame_set().frame_ids(), metadata.frame_ids());
        for (id, rgb) in [(&left.channel_id, GREEN), (&right.channel_id, RED)] {
            assert_eq!(
                result.frame_set().get(id).unwrap().image().pixel(0, 0),
                Some(rgb)
            );
        }
        let InspectionPresentationOutcome::Completed(output) = result.outcome() else {
            panic!("accepted workpiece lost")
        };
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Fail)
        );
        assert_eq!(output.channels[1].channel_id, right.channel_id);
        assert!(output.channels[1].stage_outputs.is_empty());
    }
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::CameraUnavailable(CameraUnavailable {
            channel_id: right.channel_id,
            reason: CameraUnavailableReason::CaptureInterrupted
        })
    );
    let client = app.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
    app.snapshots
        .wait_for(|s| {
            matches!(
                s.camera_status.get(&left.channel_id).map(|s| s.actor),
                Some(CameraActorProjection::Stopping(_))
            )
        })
        .await
        .unwrap();
    stop.release();
    shutdown.await.unwrap();
    assert_eq!(factory.counters(), (1, 2, 0));
}
