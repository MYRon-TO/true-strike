#[path = "support/channel.rs"]
mod channel;
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, mpsc},
};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{EnterEditModeResponse, ShutdownCompleted},
        snapshot::Screen,
        state::ApplicationLifecycle,
    },
    application::runtime::ApplicationPort,
    camera::CameraActorProjection,
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraDeviceSummary,
        CameraEnumerationError, CameraOpenError, CapturedImage,
    },
    domain::time::UtcClock,
};
use true_strike_bin::test_support::start_application_with_camera_factory;

const VALID_EMPTY: &str = r#"{
  "format_version": 3,
  "scheme_id": "shutdown_workflow",
  "revision": 1,
  "name": "Shutdown workflow",
  "channels":[{"channel_id":"main","display_name":"Main","stages": []}],
  "decision_rule": {"kind": "always_pass"}
}"#;

async fn enter_edit_mode(application: &ApplicationPort) {
    let config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(config.path(), VALID_EMPTY).unwrap();
    assert!(matches!(
        application
            .client
            .enter_edit_mode(config.path().into())
            .await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    channel::open_main(application).await;
}

#[derive(Clone)]
struct CaptureGate(Arc<(Mutex<bool>, Condvar)>);

impl CaptureGate {
    fn new() -> Self {
        Self(Arc::new((Mutex::new(false), Condvar::new())))
    }

    fn release(&self) {
        let (released, changed) = &*self.0;
        *released.lock().expect("capture gate poisoned") = true;
        changed.notify_all();
    }

    fn wait(&self) {
        let (released, changed) = &*self.0;
        let mut released = released.lock().expect("capture gate poisoned");
        while !*released {
            released = changed.wait(released).expect("capture gate poisoned");
        }
    }
}

enum CaptureStep {
    Image,
    Block(CaptureGate),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Receipt {
    ImagePublished,
    Blocking,
    Closed,
    CloseFailed,
}

struct ControlledCameraFactory {
    steps: Mutex<Option<VecDeque<CaptureStep>>>,
    close_fails: bool,
    receipts: mpsc::Sender<Receipt>,
}

impl ControlledCameraFactory {
    fn new(
        steps: impl IntoIterator<Item = CaptureStep>,
        close_fails: bool,
    ) -> (Self, mpsc::Receiver<Receipt>) {
        let (receipts, receiver) = mpsc::channel();
        (
            Self {
                steps: Mutex::new(Some(steps.into_iter().collect())),
                close_fails,
                receipts,
            },
            receiver,
        )
    }
}

impl CameraDeviceFactory for ControlledCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        Ok(vec![CameraDeviceSummary {
            device_id: "camera-0".into(),
            display_name: "Fake".into(),
        }])
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        Ok(Box::new(ControlledCamera {
            steps: self
                .steps
                .lock()
                .expect("camera script poisoned")
                .take()
                .expect("camera factory started twice"),
            close_fails: self.close_fails,
            receipts: self.receipts.clone(),
        }))
    }
}

struct UnexpectedCameraFactory;

impl CameraDeviceFactory for UnexpectedCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        panic!("shutdown from the no-camera graph must not enumerate devices");
    }

    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        panic!("shutdown from the no-camera graph must not open a device");
    }
}

struct ControlledCamera {
    steps: VecDeque<CaptureStep>,
    close_fails: bool,
    receipts: mpsc::Sender<Receipt>,
}

impl CameraDevice for ControlledCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        loop {
            match self.steps.pop_front() {
                Some(CaptureStep::Image) => {
                    let captured_at = clock.now().map_err(CameraAdapterError::ClockFailed)?;
                    let image = CapturedImage {
                        captured_at,
                        width: 1,
                        height: 1,
                        pixels: vec![1, 2, 3],
                    };
                    self.receipts.send(Receipt::ImagePublished).unwrap();
                    return Ok(image);
                }
                Some(CaptureStep::Block(gate)) => {
                    self.receipts.send(Receipt::Blocking).unwrap();
                    gate.wait();
                }
                None => return Err(CameraAdapterError::ScriptExhausted),
            }
        }
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        if self.close_fails {
            self.receipts.send(Receipt::CloseFailed).unwrap();
            Err(CameraAdapterError::CloseFailed)
        } else {
            self.receipts.send(Receipt::Closed).unwrap();
            Ok(())
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_camera_full_graph_completes_all_shutdown_waiters_after_termination() {
    let application =
        start_application_with_camera_factory(Arc::new(UnexpectedCameraFactory)).await;

    let (first, second, third) = tokio::join!(
        application.client.shutdown(),
        application.client.shutdown(),
        application.client.shutdown(),
    );

    assert_eq!(first, ShutdownCompleted);
    assert_eq!(second, ShutdownCompleted);
    assert_eq!(third, ShutdownCompleted);
    assert_eq!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Terminated
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Unavailable
    ));
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_none()
    );
    application.runtime.join().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_completion_guard_still_allows_explicit_shutdown_via_client_and_watch() {
    let mut application =
        start_application_with_camera_factory(Arc::new(UnexpectedCameraFactory)).await;
    drop(application.runtime);
    assert_eq!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Running,
        "dropping completion must not initiate shutdown"
    );

    assert_eq!(application.client.shutdown().await, ShutdownCompleted);
    application
        .snapshots
        .wait_for(|snapshot| snapshot.lifecycle == ApplicationLifecycle::Terminated)
        .await
        .expect("snapshot sender closed before explicit shutdown terminated");
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Unavailable
    ));
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values() {
    let gate = CaptureGate::new();
    let (factory, receipts) = ControlledCameraFactory::new(
        [
            CaptureStep::Image,
            CaptureStep::Block(gate.clone()),
            CaptureStep::Image,
        ],
        false,
    );
    let mut application = start_application_with_camera_factory(Arc::new(factory)).await;
    enter_edit_mode(&application).await;
    assert_eq!(receipts.recv().unwrap(), Receipt::ImagePublished);
    assert_eq!(receipts.recv().unwrap(), Receipt::Blocking);

    let retained_snapshot = application.snapshots.borrow().clone();
    let retained_frame = application
        .latest_frame
        .latest(&channel::main_channel())
        .expect("frame published");
    let client = application.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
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
        .expect("shutdown snapshot sender closed before Camera entered Stopping");
    // Stopping proves StopCamera was processed and its stop signal was set. Only then may the
    // finite fake capture return without racing into a second, unscripted capture.
    gate.release();

    assert_eq!(shutdown.await.unwrap(), ShutdownCompleted);
    assert_eq!(receipts.recv().unwrap(), Receipt::ImagePublished);
    assert_eq!(receipts.recv().unwrap(), Receipt::Closed);
    assert_eq!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Terminated
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Unavailable
    ));
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_none()
    );
    assert!(matches!(retained_snapshot.screen, Screen::Edit(_)));
    assert_eq!(retained_frame.image().pixels(), &[1, 2, 3]);
    application.runtime.join().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn camera_close_failure_panics_and_never_completes_shutdown() {
    let gate = CaptureGate::new();
    let (factory, receipts) =
        ControlledCameraFactory::new([CaptureStep::Block(gate.clone()), CaptureStep::Image], true);
    let mut application = start_application_with_camera_factory(Arc::new(factory)).await;
    enter_edit_mode(&application).await;
    assert_eq!(receipts.recv().unwrap(), Receipt::Blocking);

    let client = application.client.clone();
    let shutdown = tokio::spawn(async move { client.shutdown().await });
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
        .expect("shutdown snapshot sender closed before Camera entered Stopping");
    // Stopping proves StopCamera was processed and its stop signal was set. Only then may the
    // finite fake capture return without racing into a second, unscripted capture.
    gate.release();

    assert_eq!(receipts.recv().unwrap(), Receipt::ImagePublished);
    assert_eq!(receipts.recv().unwrap(), Receipt::CloseFailed);
    assert!(shutdown.await.unwrap_err().is_panic());
    assert_ne!(
        application.snapshots.borrow().lifecycle,
        ApplicationLifecycle::Terminated
    );
    assert!(application.runtime.join().await.unwrap_err().is_panic());
}
