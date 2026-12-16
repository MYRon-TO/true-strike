//! Deterministic scripted camera used only by automated tests.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Condvar, Mutex, mpsc},
};

use crate::domain::time::UtcClock;

use super::adapter::{
    CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraDeviceSummary,
    CameraEnumerationError, CameraOpenError, CapturedImage, SourcePixelFormat,
    captured_image_from_source,
};

#[derive(Clone, Debug)]
pub struct FakeSourceImage {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub format: FakePixelFormat,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FakePixelFormat {
    Rgb8,
    Bgr8,
}

#[derive(Clone, Debug)]
pub enum FakeCaptureStep {
    Image(FakeSourceImage),
    Block(FakeBarrier),
    Fail,
    Panic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FakeReceipt {
    Opening,
    Closing,
    Started,
    ImageAcquired,
    ClockRead,
    Converted,
    Blocking,
    Released,
    CaptureFailed,
    Closed,
    CloseFailed,
    PartialInitializationReleased,
}

#[derive(Clone, Debug)]
pub struct FakeBarrier(Arc<(Mutex<bool>, Condvar)>);

impl Default for FakeBarrier {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeBarrier {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(false), Condvar::new())))
    }

    pub fn release(&self) {
        let (released, changed) = &*self.0;
        *released.lock().expect("fake barrier mutex poisoned") = true;
        changed.notify_all();
    }

    pub fn reset(&self) {
        let (released, _) = &*self.0;
        *released.lock().expect("fake barrier mutex poisoned") = false;
    }

    fn wait(&self) {
        let (released, changed) = &*self.0;
        let mut released = released.lock().expect("fake barrier mutex poisoned");
        while !*released {
            released = changed
                .wait(released)
                .expect("fake barrier mutex poisoned while waiting");
        }
    }
}

pub struct FakeCameraFactory {
    initialization_fails: bool,
    steps: Mutex<Option<VecDeque<FakeCaptureStep>>>,
    close_fails: bool,
    receipts: mpsc::Sender<FakeReceipt>,
}

impl FakeCameraFactory {
    pub fn scripted(
        steps: impl IntoIterator<Item = FakeCaptureStep>,
        close_fails: bool,
    ) -> (Self, mpsc::Receiver<FakeReceipt>) {
        let (receipts, receiver) = mpsc::channel();
        (
            Self {
                initialization_fails: false,
                steps: Mutex::new(Some(steps.into_iter().collect())),
                close_fails,
                receipts,
            },
            receiver,
        )
    }

    pub fn failing_initialization() -> (Self, mpsc::Receiver<FakeReceipt>) {
        let (mut factory, receiver) = Self::scripted([], false);
        factory.initialization_fails = true;
        (factory, receiver)
    }
}

impl CameraDeviceFactory for FakeCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        Ok(vec![CameraDeviceSummary {
            device_id: "camera-0".into(),
            display_name: "Fake camera".into(),
        }])
    }

    fn open(&self, device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        if device_id != "camera-0" {
            return Err(CameraOpenError::DeviceNotFound);
        }
        if self.initialization_fails {
            return Err(CameraOpenError::BackendInitializationFailed);
        }
        let steps = self
            .steps
            .lock()
            .expect("fake script mutex poisoned")
            .take()
            .expect("fake factory may only open one device");
        let _ = self.receipts.send(FakeReceipt::Started);
        Ok(Box::new(FakeCameraDevice {
            steps,
            close_fails: self.close_fails,
            close_gate: None,
            closed: false,
            receipts: self.receipts.clone(),
            lease: None,
        }))
    }
}

struct FakeCameraDevice {
    steps: VecDeque<FakeCaptureStep>,
    close_fails: bool,
    close_gate: Option<FakeBarrier>,
    closed: bool,
    receipts: mpsc::Sender<FakeReceipt>,
    lease: Option<(Arc<Mutex<MultiDeviceState>>, String)>,
}

impl FakeCameraDevice {
    fn receipt(&self, receipt: FakeReceipt) {
        let _ = self.receipts.send(receipt);
    }

    fn release_lease(&mut self) {
        if let Some((shared, device_id)) = self.lease.take() {
            assert!(
                shared
                    .lock()
                    .expect("multi-device fake mutex poisoned")
                    .occupied
                    .remove(&device_id),
                "fake device lease released more than once"
            );
        }
    }
}

impl CameraDevice for FakeCameraDevice {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        loop {
            match self.steps.pop_front() {
                Some(FakeCaptureStep::Block(barrier)) => {
                    self.receipt(FakeReceipt::Blocking);
                    barrier.wait();
                    self.receipt(FakeReceipt::Released);
                }
                Some(FakeCaptureStep::Fail) => {
                    self.receipt(FakeReceipt::CaptureFailed);
                    return Err(CameraAdapterError::CaptureFailed);
                }
                Some(FakeCaptureStep::Panic) => panic!("scripted camera thread panic"),
                Some(FakeCaptureStep::Image(image)) => {
                    self.receipt(FakeReceipt::ImageAcquired);
                    let captured_at = clock.now().map_err(CameraAdapterError::ClockFailed);
                    self.receipt(FakeReceipt::ClockRead);
                    let captured_at = captured_at?;
                    let format = match image.format {
                        FakePixelFormat::Rgb8 => SourcePixelFormat::Rgb8,
                        FakePixelFormat::Bgr8 => SourcePixelFormat::Bgr8,
                    };
                    let result = captured_image_from_source(
                        captured_at,
                        image.width,
                        image.height,
                        image.stride,
                        format,
                        &image.bytes,
                    );
                    if result.is_ok() {
                        self.receipt(FakeReceipt::Converted);
                    }
                    return result;
                }
                None => return Err(CameraAdapterError::ScriptExhausted),
            }
        }
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        assert!(!self.closed, "fake camera closed more than once");
        self.closed = true;
        if let Some(gate) = self.close_gate.take() {
            self.receipt(FakeReceipt::Closing);
            gate.wait();
        }
        if self.close_fails {
            self.receipt(FakeReceipt::CloseFailed);
            Err(CameraAdapterError::CloseFailed)
        } else {
            self.release_lease();
            self.receipt(FakeReceipt::Closed);
            Ok(())
        }
    }
}

impl Drop for FakeCameraDevice {
    fn drop(&mut self) {
        self.release_lease();
    }
}

/// Shared deterministic multi-device backend for camera session tests.
#[derive(Clone)]
pub struct MultiDeviceFakeFactory {
    shared: Arc<Mutex<MultiDeviceState>>,
    receipts: mpsc::Sender<FakeReceipt>,
}

struct OpenScript {
    steps: VecDeque<FakeCaptureStep>,
    open_gate: Option<FakeBarrier>,
    close_gate: Option<FakeBarrier>,
    receipts: mpsc::Sender<FakeReceipt>,
}

struct MultiDeviceState {
    devices: Vec<CameraDeviceSummary>,
    scripts: HashMap<String, VecDeque<OpenScript>>,
    occupied: HashSet<String>,
    partial_failures: HashMap<String, usize>,
    enumerate_calls: usize,
    open_calls: usize,
}

impl MultiDeviceFakeFactory {
    pub fn new(
        devices: impl IntoIterator<Item = (&'static str, &'static str)>,
    ) -> (Self, mpsc::Receiver<FakeReceipt>) {
        let devices: Vec<_> = devices
            .into_iter()
            .map(|(device_id, display_name)| CameraDeviceSummary {
                device_id: device_id.into(),
                display_name: display_name.into(),
            })
            .collect();
        let scripts = devices
            .iter()
            .map(|device| (device.device_id.clone(), VecDeque::new()))
            .collect();
        let (receipts, receiver) = mpsc::channel();
        (
            Self {
                shared: Arc::new(Mutex::new(MultiDeviceState {
                    devices,
                    scripts,
                    occupied: HashSet::new(),
                    partial_failures: HashMap::new(),
                    enumerate_calls: 0,
                    open_calls: 0,
                })),
                receipts,
            },
            receiver,
        )
    }

    pub fn push_script(&self, device_id: &str, steps: impl IntoIterator<Item = FakeCaptureStep>) {
        self.enqueue(
            device_id,
            OpenScript {
                steps: steps.into_iter().collect(),
                open_gate: None,
                close_gate: None,
                receipts: self.receipts.clone(),
            },
        );
    }

    /// Receipts for this opening only, independent of other devices and reopens.
    pub fn push_controlled_script(
        &self,
        device_id: &str,
        steps: impl IntoIterator<Item = FakeCaptureStep>,
        open_gate: Option<FakeBarrier>,
        close_gate: Option<FakeBarrier>,
    ) -> mpsc::Receiver<FakeReceipt> {
        let (receipts, receiver) = mpsc::channel();
        self.enqueue(
            device_id,
            OpenScript {
                steps: steps.into_iter().collect(),
                open_gate,
                close_gate,
                receipts,
            },
        );
        receiver
    }

    fn enqueue(&self, device_id: &str, script: OpenScript) {
        self.shared
            .lock()
            .expect("multi-device fake mutex poisoned")
            .scripts
            .get_mut(device_id)
            .expect("unknown fake device")
            .push_back(script);
    }

    pub fn fail_after_acquire_once(&self, device_id: &str) {
        *self
            .shared
            .lock()
            .expect("multi-device fake mutex poisoned")
            .partial_failures
            .entry(device_id.into())
            .or_default() += 1;
    }

    pub fn counters(&self) -> (usize, usize, usize) {
        let state = self
            .shared
            .lock()
            .expect("multi-device fake mutex poisoned");
        (
            state.enumerate_calls,
            state.open_calls,
            state.occupied.len(),
        )
    }
}

impl CameraDeviceFactory for MultiDeviceFakeFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        let mut state = self
            .shared
            .lock()
            .expect("multi-device fake mutex poisoned");
        state.enumerate_calls += 1;
        Ok(state.devices.clone())
    }

    fn open(&self, device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        let mut state = self
            .shared
            .lock()
            .expect("multi-device fake mutex poisoned");
        state.open_calls += 1;
        if !state.scripts.contains_key(device_id) {
            return Err(CameraOpenError::DeviceNotFound);
        }
        if !state.occupied.insert(device_id.into()) {
            return Err(CameraOpenError::DeviceBusy);
        }
        let partial_failure = state
            .partial_failures
            .get_mut(device_id)
            .is_some_and(|remaining| {
                if *remaining == 0 {
                    false
                } else {
                    *remaining -= 1;
                    true
                }
            });
        if partial_failure {
            assert!(state.occupied.remove(device_id));
            let _ = self
                .receipts
                .send(FakeReceipt::PartialInitializationReleased);
            return Err(CameraOpenError::BackendInitializationFailed);
        }
        let script = state
            .scripts
            .get_mut(device_id)
            .expect("device disappeared")
            .pop_front()
            .expect("missing fake open script");
        drop(state);
        if let Some(gate) = script.open_gate {
            let _ = script.receipts.send(FakeReceipt::Opening);
            gate.wait();
        }
        let _ = script.receipts.send(FakeReceipt::Started);
        Ok(Box::new(FakeCameraDevice {
            steps: script.steps,
            close_gate: script.close_gate,
            close_fails: false,
            closed: false,
            receipts: script.receipts,
            lease: Some((self.shared.clone(), device_id.into())),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::domain::time::{UtcClockError, UtcTimestamp};

    use super::*;

    struct CountingClock {
        calls: AtomicUsize,
        fails: bool,
    }

    impl UtcClock for CountingClock {
        fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fails {
                Err(UtcClockError::OutOfRange)
            } else {
                Ok(UtcTimestamp::new(42, 7).unwrap())
            }
        }
    }

    fn image(format: FakePixelFormat, bytes: Vec<u8>) -> FakeSourceImage {
        FakeSourceImage {
            width: 1,
            height: 1,
            stride: 3,
            format,
            bytes,
        }
    }

    #[test]
    fn capture_reads_utc_once_after_complete_image_and_before_conversion() {
        let (factory, receipts) = FakeCameraFactory::scripted(
            [FakeCaptureStep::Image(image(
                FakePixelFormat::Bgr8,
                vec![3, 2, 1],
            ))],
            false,
        );
        let mut device = factory.open("camera-0").unwrap();
        let clock = CountingClock {
            calls: AtomicUsize::new(0),
            fails: false,
        };
        let captured = device.capture(&clock).unwrap();
        assert_eq!(captured.pixels, [1, 2, 3]);
        assert_eq!(clock.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receipts.try_iter().collect::<Vec<_>>(),
            [
                FakeReceipt::Started,
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
            ]
        );
    }

    #[test]
    fn barriers_control_blocking_and_late_results_without_sleep() {
        let barrier = FakeBarrier::new();
        let (factory, receipts) = FakeCameraFactory::scripted(
            [
                FakeCaptureStep::Block(barrier.clone()),
                FakeCaptureStep::Image(image(FakePixelFormat::Rgb8, vec![1, 2, 3])),
            ],
            false,
        );
        let thread = std::thread::spawn(move || {
            let mut device = factory.open("camera-0").unwrap();
            device
                .capture(&CountingClock {
                    calls: AtomicUsize::new(0),
                    fails: false,
                })
                .unwrap()
        });
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
        barrier.release();
        assert_eq!(thread.join().unwrap().pixels, [1, 2, 3]);
        assert_eq!(receipts.recv().unwrap(), FakeReceipt::Released);
    }

    #[test]
    fn scripts_initialization_capture_conversion_clock_and_close_failures() {
        let (factory, _) = FakeCameraFactory::failing_initialization();
        assert!(matches!(
            factory.open("camera-0"),
            Err(CameraOpenError::BackendInitializationFailed)
        ));

        let (factory, _) = FakeCameraFactory::scripted([FakeCaptureStep::Fail], true);
        let mut device = factory.open("camera-0").unwrap();
        let clock = CountingClock {
            calls: AtomicUsize::new(0),
            fails: false,
        };
        assert_eq!(
            device.capture(&clock),
            Err(CameraAdapterError::CaptureFailed)
        );
        assert_eq!(device.close(), Err(CameraAdapterError::CloseFailed));

        let (factory, _) = FakeCameraFactory::scripted(
            [FakeCaptureStep::Image(image(
                FakePixelFormat::Rgb8,
                vec![1, 2],
            ))],
            false,
        );
        let mut device = factory.open("camera-0").unwrap();
        assert!(matches!(
            device.capture(&clock),
            Err(CameraAdapterError::ConversionFailed(_))
        ));

        let (factory, _) = FakeCameraFactory::scripted(
            [FakeCaptureStep::Image(image(
                FakePixelFormat::Rgb8,
                vec![1, 2, 3],
            ))],
            false,
        );
        let mut device = factory.open("camera-0").unwrap();
        let failing_clock = CountingClock {
            calls: AtomicUsize::new(0),
            fails: true,
        };
        assert_eq!(
            device.capture(&failing_clock),
            Err(CameraAdapterError::ClockFailed(UtcClockError::OutOfRange))
        );
        assert_eq!(failing_clock.calls.load(Ordering::SeqCst), 1);
    }
}
