#[path = "../tests/support/channel.rs"]
mod channel;
use super::*;
use crate::{
    app_controller::{
        message::{
            EnterEditModeResponse, EnterProductionModeResponse, ExtractColorTargetResponse,
            ExtractShapeTemplateResponse, InspectionScope, ModifyDraftResponse, ReturnHomeResponse,
            SaveDraftResponse, ShapeExtractionSource, ShapePreprocessing, ShutdownCompleted,
            StartProductionInspectionResponse, StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::{CommandStatus, Screen},
        state::ApplicationLifecycle,
    },
    camera::{
        CameraActorProjection,
        adapter::{
            CameraDevice, CameraDeviceFactory, CameraDeviceSummary, CameraEnumerationError,
            CameraOpenError,
        },
        fake::{
            FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakePixelFormat, FakeReceipt,
            FakeSourceImage,
        },
    },
    scheme::DraftMutation,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const VALID_EMPTY: &[u8] = br#"{
    "format_version":3,"scheme_id":"empty_production","revision":1,"name":"Empty production",
    "channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}
}"#;

#[derive(Default)]
struct EmptyCameraFactory {
    enumerate_calls: AtomicUsize,
    open_calls: AtomicUsize,
}

impl CameraDeviceFactory for EmptyCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        self.enumerate_calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![])
    }

    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        Err(CameraOpenError::DeviceNotFound)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_startup_with_no_devices_is_running_home_without_camera_actor_or_open() {
    let factory = Arc::new(EmptyCameraFactory::default());
    let started = start_application_with_camera_factory(factory.clone()).await;
    assert_eq!(
        started.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Running
    );
    assert!(matches!(started.snapshots.borrow().screen, Screen::Home));
    assert!(started.snapshots.borrow().camera_status.is_empty());
    assert_eq!(factory.enumerate_calls.load(Ordering::SeqCst), 0);
    assert_eq!(factory.open_calls.load(Ordering::SeqCst), 0);
    assert!(
        started
            .latest_frame
            .latest(&channel::main_channel())
            .is_none()
    );
    started.runtime.cleanup_for_test().await;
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
    let mut application = start_application_with_camera_factory(Arc::new(factory)).await;
    let config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(config.path(), VALID_EMPTY).unwrap();
    assert!(matches!(
        application
            .client
            .enter_edit_mode(config.path().into())
            .await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    channel::open_main(&application).await;
    assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
    assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);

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
            .enter_production_mode(
                PathBuf::from("ignored"),
                crate::domain::id::PairingIdGenerator::new().next(),
                vec![]
            )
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
                    channel_id: channel::main_channel(),
                    search_roi: crate::scheme::NormalizedRoi {
                        x: 0.0,
                        y: 0.0,
                        width: 1.0,
                        height: 1.0
                    },
                    preprocessing: ShapePreprocessing {
                        low_threshold: 40,
                        high_threshold: 80
                    },
                }
            )
            .await,
        ExtractShapeTemplateResponse::ShuttingDown
    );
    assert_eq!(
        application
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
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
        Screen::Unavailable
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
    let (stage_tx, mut stages) = tokio::sync::mpsc::unbounded_channel();
    let mut application =
        start_application_with_camera_factory_and_shutdown_receipts(Arc::new(factory), stage_tx)
            .await;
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
                .enter_production_mode(
                    config.path().into(),
                    channel::begin(
                        &application,
                        channel::PairingSource::Production(config.path().into())
                    )
                    .await,
                    channel::main_binding()
                        .into_iter()
                        .map(Into::into)
                        .collect()
                )
                .await,
            EnterProductionModeResponse::EnteredProductionMode(_)
        )),
    }
    if matches!(origin, ShutdownOrigin::Edit) {
        channel::open_main(&application).await;
    }
    if !matches!(origin, ShutdownOrigin::Home) {
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ImageAcquired);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::ClockRead);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Converted);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
        assert!(
            application
                .latest_frame
                .latest(&channel::main_channel())
                .is_some()
        );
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
            "no active session must not open or stop a camera"
        );
    } else {
        application
            .snapshots
            .wait_for(|snapshot| {
                snapshot.lifecycle == ApplicationLifecycle::ShuttingDown
                    && matches!(
                        snapshot
                            .camera_status
                            .get(&channel::main_channel())
                            .map(|s| s.actor),
                        Some(CameraActorProjection::Stopping(_))
                    )
            })
            .await
            .expect("camera did not reach Stopping");
        assert!(matches!(
            application.snapshots.borrow().screen,
            Screen::Unavailable
        ));
        assert!(
            application
                .latest_frame
                .latest(&channel::main_channel())
                .is_some()
        );
        capture.release();
    }
    assert_eq!(completed.await.unwrap(), ShutdownCompleted);
    let expected = if matches!(origin, ShutdownOrigin::Home) {
        vec![
            ShutdownStage::InspectionIdle,
            ShutdownStage::WorkerClosed,
            ShutdownStage::ActorClosed,
            ShutdownStage::StoreCleared,
        ]
    } else {
        vec![
            ShutdownStage::CameraStopped,
            ShutdownStage::InspectionIdle,
            ShutdownStage::WorkerClosed,
            ShutdownStage::ActorClosed,
            ShutdownStage::StoreCleared,
        ]
    };
    for expected in expected {
        assert_eq!(stages.recv().await, Some(expected));
    }
    assert!(stages.try_recv().is_err());
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_none()
    );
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
