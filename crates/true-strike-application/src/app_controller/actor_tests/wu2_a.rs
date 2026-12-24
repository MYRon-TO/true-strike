use super::*;

use std::sync::{
    Condvar,
    atomic::{AtomicUsize, Ordering},
};

use crate::app_controller::snapshot::{CameraStatus, InspectionStatus, Screen};
use crate::camera::adapter::{
    CameraDevice, CameraDeviceFactory, CameraDeviceSummary, CameraEnumerationError, CameraOpenError,
};
use crate::camera::fake::{FakeReceipt, MultiDeviceFakeFactory};

struct Harness {
    app: AppController,
    reader: crate::frame_store::ChannelFrameReader,
    _projection: watch::Sender<InspectionActorProjection>,
    _events: mpsc::UnboundedSender<InspectionEvent>,
}

fn harness(factory: Arc<dyn CameraDeviceFactory>) -> Harness {
    let store = ChannelFrameStore::default();
    let reader = store.reader();
    let camera = CameraSessionDependencies::new(
        factory,
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (projection, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events, events_rx) = mpsc::unbounded_channel();
    let app = spawn_app_controller_with_commands(
        camera,
        SchemeManager::from_registry(Arc::new(OperatorRegistry::formal(
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        ))),
        store,
        Arc::new(TestInspection),
        Arc::new(TestAuthoringService::new(
            Arc::new(SharedColorExtraction),
            Arc::new(SharedShapeExtraction),
        )),
        Arc::new(test_presentation_registry()),
        projection_rx,
        events_rx,
        None,
    );
    Harness {
        app,
        reader,
        _projection: projection,
        _events: events,
    }
}

#[derive(Default)]
struct BlockingEnumerationGate {
    released: Mutex<bool>,
    changed: Condvar,
    started: Mutex<Option<oneshot::Sender<std::thread::ThreadId>>>,
}

impl BlockingEnumerationGate {
    fn with_receipt() -> (Arc<Self>, oneshot::Receiver<std::thread::ThreadId>) {
        let (started, receipt) = oneshot::channel();
        (
            Arc::new(Self {
                released: Mutex::new(false),
                changed: Condvar::new(),
                started: Mutex::new(Some(started)),
            }),
            receipt,
        )
    }

    fn arrive_and_wait(&self) {
        if let Some(started) = self.started.lock().unwrap().take() {
            let _ = started.send(std::thread::current().id());
        }
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.changed.wait(released).unwrap();
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

struct ControlledEnumerationFactory {
    gate: Arc<BlockingEnumerationGate>,
    enumerate_calls: AtomicUsize,
    open_calls: AtomicUsize,
}

impl CameraDeviceFactory for ControlledEnumerationFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        self.enumerate_calls.fetch_add(1, Ordering::SeqCst);
        self.gate.arrive_and_wait();
        Ok(vec![CameraDeviceSummary {
            device_id: "stable-camera-id".into(),
            display_name: "Stable camera name".into(),
        }])
    }

    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        Err(CameraOpenError::DeviceNotFound)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_enumeration_is_reliable_blocking_in_home_and_exactly_once_per_command() {
    let (gate, started) = BlockingEnumerationGate::with_receipt();
    let factory = Arc::new(ControlledEnumerationFactory {
        gate: gate.clone(),
        enumerate_calls: AtomicUsize::new(0),
        open_calls: AtomicUsize::new(0),
    });
    let mut harness = harness(factory.clone());
    harness.app.wait_until_running().await;
    harness.app.snapshots.borrow_and_update();

    let client = harness.app.client.clone();
    let response = tokio::spawn(async move {
        client
            .begin_pairing(PairingSource::Production("part".into()))
            .await
    });
    let enumeration_thread = started.await.unwrap();
    assert_ne!(enumeration_thread, std::thread::current().id());
    harness
        .app
        .snapshots
        .wait_for(|snapshot| {
            matches!(
                snapshot.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::BeginningPairing,
                    ..
                }
            )
        })
        .await
        .unwrap();
    assert!(!response.is_finished());
    assert!(matches!(
        harness.app.snapshots.borrow().screen,
        Screen::Home
    ));

    let projection_frame = frame(17);
    let projection_metadata = metadata(ModeSessionIdGenerator::new().next(), &projection_frame);
    harness
        ._projection
        .send(InspectionActorProjection::Running(projection_metadata))
        .unwrap();
    harness
        .app
        .snapshots
        .wait_for(|snapshot| {
            matches!(
                snapshot.inspection_status,
                InspectionStatus::BusyWithPreviousSession { .. }
            ) && matches!(
                snapshot.command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::BeginningPairing,
                    ..
                }
            )
        })
        .await
        .unwrap();

    gate.release();
    let expected = vec![CameraDeviceSummary {
        device_id: "stable-camera-id".into(),
        display_name: "Stable camera name".into(),
    }];
    let BeginPairingResponse::PairingStarted {
        pairing_id,
        devices,
    } = response.await.unwrap()
    else {
        panic!()
    };
    assert_eq!(devices, expected);
    assert_eq!(
        harness.app.snapshots.borrow().command_status,
        CommandStatus::Idle
    );
    harness.app.client.cancel_pairing(pairing_id).await;
    assert!(
        matches!(harness.app.client.begin_pairing(PairingSource::Production("part".into())).await,BeginPairingResponse::PairingStarted{devices,..} if devices == expected)
    );
    assert_eq!(factory.enumerate_calls.load(Ordering::SeqCst), 2);
    assert_eq!(factory.open_calls.load(Ordering::SeqCst), 0);

    harness.app.completion.abort();
}

struct EnumerationFailureFactory {
    calls: AtomicUsize,
}

impl CameraDeviceFactory for EnumerationFailureFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(CameraEnumerationError::BackendInitializationFailed)
    }

    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        panic!("enumeration failure test must not open a camera")
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_enumeration_failure_has_one_reliable_response_and_returns_idle() {
    let factory = Arc::new(EnumerationFailureFactory {
        calls: AtomicUsize::new(0),
    });
    let mut harness = harness(factory.clone());
    harness.app.wait_until_running().await;

    assert_eq!(
        harness
            .app
            .client
            .begin_pairing(PairingSource::Production("part".into()))
            .await,
        BeginPairingResponse::EnumerationFailed(
            CameraEnumerationError::BackendInitializationFailed
        )
    );
    assert_eq!(factory.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        harness
            .app
            .client
            .begin_pairing(PairingSource::Production("part".into()))
            .await,
        BeginPairingResponse::EnumerationFailed(
            CameraEnumerationError::BackendInitializationFailed
        )
    );
    assert_eq!(factory.calls.load(Ordering::SeqCst), 2);
    assert!(harness.app.snapshots.borrow().pairing_status.is_none());
    assert_eq!(
        harness.app.snapshots.borrow().command_status,
        CommandStatus::Idle
    );
    assert!(matches!(
        harness.app.snapshots.borrow().screen,
        Screen::Home
    ));

    harness.app.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_enumeration_is_rejected_in_production_without_factory_call() {
    let barrier = FakeBarrier::new();
    let (factory, _receipts) = MultiDeviceFakeFactory::new([("camera-0", "Fake camera")]);
    factory.push_script(
        "camera-0",
        [
            FakeCaptureStep::Block(barrier.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
    );
    let factory = Arc::new(factory);
    let mut harness = harness(factory.clone());
    harness.app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    assert!(matches!(
        harness
            .app
            .client
            .pair_production(file.path().into(), main_bindings())
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));

    assert!(matches!(
        harness
            .app
            .client
            .begin_pairing(PairingSource::Production("part".into()))
            .await,
        BeginPairingResponse::InvalidMode(InvalidMode {
            actual: AppMode::ProductionMode,
            expected: &[AppMode::Home, AppMode::EditMode],
            ..
        })
    ));
    assert_eq!(factory.counters(), (1, 1, 1));

    assert_eq!(
        return_home_after_camera_stop_boundary(&mut harness.app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    harness.app.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_config_load_and_validation_failures_perform_zero_camera_opens() {
    let (factory, _receipts) = MultiDeviceFakeFactory::new([("camera-0", "Fake camera")]);
    let factory = Arc::new(factory);
    let mut harness = harness(factory.clone());
    harness.app.wait_until_running().await;
    let missing = tempfile::tempdir().unwrap().path().join("missing.json");
    assert!(matches!(
        harness.app.client.enter_edit_mode(missing.clone()).await,
        EnterEditModeResponse::ConfigLoadFailed { .. }
    ));
    let id = harness
        .app
        .client
        .pair(PairingSource::Production(missing.clone()))
        .await;
    assert!(matches!(
        harness
            .app
            .client
            .enter_production_mode(missing, id, online(main_bindings()))
            .await,
        EnterProductionModeResponse::ConfigLoadFailed { .. }
    ));
    harness.app.client.cancel_pairing(id).await;

    let invalid = tempfile::NamedTempFile::new().unwrap();
    let invalid_config = String::from_utf8(VALID_EMPTY.to_vec())
        .unwrap()
        .replace("Empty production", "");
    std::fs::write(invalid.path(), invalid_config).unwrap();
    assert!(matches!(
        harness
            .app
            .client
            .enter_edit_mode(invalid.path().into())
            .await,
        EnterEditModeResponse::ConfigInvalid { .. }
    ));
    assert!(matches!(
        harness
            .app
            .client
            .pair_production(invalid.path().into(), main_bindings())
            .await,
        EnterProductionModeResponse::ConfigInvalid { .. }
    ));
    assert_eq!(factory.counters(), (2, 0, 0));
    assert!(matches!(
        harness.app.snapshots.borrow().screen,
        Screen::Home
    ));

    harness.app.completion.abort();
}

struct OpenFailureFactory {
    error: CameraOpenError,
    open_calls: AtomicUsize,
    open_in_flight: AtomicUsize,
}

impl CameraDeviceFactory for OpenFailureFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        Ok(vec![CameraDeviceSummary {
            device_id: "failing-camera".into(),
            display_name: "Failing camera".into(),
        }])
    }

    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        self.open_in_flight.fetch_add(1, Ordering::SeqCst);
        self.open_in_flight.fetch_sub(1, Ordering::SeqCst);
        Err(self.error)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_failures_preserve_edit_or_home_and_release_temporary_resources() {
    for error in [
        CameraOpenError::DeviceNotFound,
        CameraOpenError::DeviceBusy,
        CameraOpenError::UnsupportedMode,
        CameraOpenError::BackendInitializationFailed,
    ] {
        let factory = Arc::new(OpenFailureFactory {
            error,
            open_calls: AtomicUsize::new(0),
            open_in_flight: AtomicUsize::new(0),
        });
        let mut harness = harness(factory.clone());
        harness.app.wait_until_running().await;
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), VALID_EMPTY).unwrap();

        let bindings = vec![CameraBinding {
            channel_id: main_channel(),
            device_id: "failing-camera".into(),
        }];
        let unavailable = CameraUnavailable {
            channel_id: main_channel(),
            reason: CameraUnavailableReason::OpenFailed(error),
        };
        let session = enter_edit::enter(&harness.app.client, file.path()).await;
        assert_eq!(factory.open_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            harness
                .app
                .client
                .pair_edit(session, 0, bindings.clone(), &[])
                .await,
            ApplyEditBindingsResponse::CameraUnavailable(unavailable.clone())
        );
        assert!(matches!(
            harness.app.snapshots.borrow().screen,
            Screen::Edit(_)
        ));
        assert!(harness.app.snapshots.borrow().camera_status.is_empty());
        assert!(harness.reader.latest(&main_channel()).is_none());
        assert_eq!(factory.open_in_flight.load(Ordering::SeqCst), 0);
        assert_eq!(
            harness.app.client.return_home().await,
            ReturnHomeResponse::ReturnedHome
        );
        assert_eq!(
            harness
                .app
                .client
                .pair_production(file.path().into(), bindings)
                .await,
            EnterProductionModeResponse::CameraUnavailable(unavailable)
        );
        assert!(matches!(
            harness.app.snapshots.borrow().screen,
            Screen::Home
        ));
        assert!(harness.app.snapshots.borrow().camera_status.is_empty());
        assert!(harness.reader.latest(&main_channel()).is_none());
        assert_eq!(factory.open_calls.load(Ordering::SeqCst), 2);
        assert_eq!(factory.open_in_flight.load(Ordering::SeqCst), 0);

        harness.app.completion.abort();
    }
}

struct BlockingOpenFactory {
    inner: crate::camera::fake::FakeCameraFactory,
    gate: Arc<BlockingEnumerationGate>,
    open_calls: AtomicUsize,
}

impl CameraDeviceFactory for BlockingOpenFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        self.inner.enumerate()
    }

    fn open(&self, device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        self.gate.arrive_and_wait();
        self.inner.open(device_id)
    }
}

async fn assert_atomic_entry(edit: bool) {
    let capture = FakeBarrier::new();
    let (inner, receipts) = crate::camera::fake::FakeCameraFactory::scripted(
        [
            FakeCaptureStep::Block(capture.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
        false,
    );
    let (gate, open_started) = BlockingEnumerationGate::with_receipt();
    let factory = Arc::new(BlockingOpenFactory {
        inner,
        gate: gate.clone(),
        open_calls: AtomicUsize::new(0),
    });
    let mut harness = harness(factory.clone());
    harness.app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();

    let client = harness.app.client.clone();
    let path = file.path().to_path_buf();
    let entering = tokio::spawn(async move {
        if edit {
            match client.enter_edit_mode(path).await {
                EnterEditModeResponse::EnteredEditMode(session) => {
                    assert_eq!(
                        client.pair_edit(session, 0, main_bindings(), &[]).await,
                        ApplyEditBindingsResponse::EditBindingsApplied(main_bindings())
                    );
                    session
                }
                response => panic!("unexpected edit response: {response:?}"),
            }
        } else {
            match client.pair_production(path, main_bindings()).await {
                EnterProductionModeResponse::EnteredProductionMode(session) => session,
                response => panic!("unexpected production response: {response:?}"),
            }
        }
    });
    let open_thread = open_started.await.unwrap();
    assert_ne!(open_thread, std::thread::current().id());
    assert!(!entering.is_finished());
    assert!(matches!(
        (&harness.app.snapshots.borrow().screen, edit),
        (Screen::Home, false) | (Screen::Edit(_), true)
    ));
    assert_eq!(
        harness.app.snapshots.borrow().camera_status,
        CameraStatus::new()
    );
    assert!(matches!(
        harness.app.snapshots.borrow().command_status,
        CommandStatus::Executing {
            operation: ForegroundOperation::ApplyingEditBindings,
            ..
        } | CommandStatus::Executing {
            operation: ForegroundOperation::EnteringProductionMode,
            ..
        }
    ));

    gate.release();
    let session = entering.await.unwrap();
    assert_eq!(factory.open_calls.load(Ordering::SeqCst), 1);
    assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
    assert_eq!(harness.app.snapshots.borrow().camera_status.len(), 1);
    assert_eq!(
        harness.app.snapshots.borrow().camera_status[&main_channel()].actor,
        CameraActorProjection::Capturing
    );
    if edit {
        assert!(matches!(
            &harness.app.snapshots.borrow().screen,
            Screen::Edit(screen) if screen.mode_session_id == session
        ));
    } else {
        assert!(matches!(
            &harness.app.snapshots.borrow().screen,
            Screen::Production(screen) if screen.mode_session_id == session
        ));
    }

    assert_eq!(
        return_home_after_camera_stop_boundary(&mut harness.app, &capture).await,
        ReturnHomeResponse::ReturnedHome
    );
    harness.app.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_modes_commit_only_after_open_and_match_the_active_session() {
    assert_atomic_entry(true).await;
    assert_atomic_entry(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_controller_first_frame_guards_keep_inspection_and_affected_extractions_at_no_frame() {
    let edit_barrier = FakeBarrier::new();
    let production_barrier = FakeBarrier::new();
    let (factory, _receipts) = MultiDeviceFakeFactory::new([("camera-0", "Fake camera")]);
    factory.push_script(
        "camera-0",
        [
            FakeCaptureStep::Block(edit_barrier.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
    );
    factory.push_script(
        "camera-0",
        [
            FakeCaptureStep::Block(production_barrier.clone()),
            FakeCaptureStep::Image(terminal_camera_image()),
        ],
    );
    let mut harness = harness(Arc::new(factory));
    harness.app.wait_until_running().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();

    enter_edit::enter_with_camera(&harness.app.client, file.path()).await;
    assert_eq!(
        harness
            .app
            .client
            .extract_color_target_from(
                0,
                ColorExtractionSource::NewStage {
                    channel_id: main_channel(),
                    stage_id: crate::domain::id::StageId::new("new_color").unwrap(),
                    roi: crate::scheme::NormalizedRoi {
                        x: 0.0,
                        y: 0.0,
                        width: 1.0,
                        height: 1.0,
                    },
                },
            )
            .await,
        ExtractColorTargetResponse::NoFrame
    );
    assert_eq!(
        harness
            .app
            .client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: main_channel(),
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
        ExtractShapeTemplateResponse::NoFrame
    );
    assert_eq!(
        harness
            .app
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::NoFrame(main_channel())
    );

    assert_eq!(
        return_home_after_camera_stop_boundary(&mut harness.app, &edit_barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        harness
            .app
            .client
            .pair_production(file.path().into(), main_bindings())
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    assert_eq!(
        harness.app.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame(main_channel())
    );
    assert!(harness.reader.latest(&main_channel()).is_none());

    assert_eq!(
        return_home_after_camera_stop_boundary(&mut harness.app, &production_barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    harness.app.completion.abort();
}
