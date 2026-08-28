//! Deterministic scripted camera used only by automated tests.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, mpsc},
};

use crate::domain::time::UtcClock;

use super::adapter::{
    CameraAdapterError, CameraDevice, CameraDeviceFactory, CapturedImage, SourcePixelFormat,
    captured_image_from_source,
};

#[derive(Clone, Debug)]
pub(crate) struct FakeSourceImage {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub format: FakePixelFormat,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FakePixelFormat {
    Rgb8,
    Bgr8,
}

#[derive(Clone, Debug)]
pub(crate) enum FakeCaptureStep {
    Image(FakeSourceImage),
    Block(FakeBarrier),
    Fail,
    Panic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FakeReceipt {
    Started,
    ImageAcquired,
    ClockRead,
    Converted,
    Blocking,
    Released,
    CaptureFailed,
    Closed,
    CloseFailed,
}

#[derive(Clone, Debug)]
pub(crate) struct FakeBarrier(Arc<(Mutex<bool>, Condvar)>);

impl FakeBarrier {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(false), Condvar::new())))
    }

    pub fn release(&self) {
        let (released, changed) = &*self.0;
        *released.lock().expect("fake barrier mutex poisoned") = true;
        changed.notify_all();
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

pub(crate) struct FakeCameraFactory {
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
    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        if self.initialization_fails {
            return Err(CameraAdapterError::InitializationFailed);
        }
        let steps = self
            .steps
            .lock()
            .expect("fake script mutex poisoned")
            .take()
            .expect("fake factory may only start one device");
        let _ = self.receipts.send(FakeReceipt::Started);
        Ok(Box::new(FakeCameraDevice {
            steps,
            close_fails: self.close_fails,
            closed: false,
            receipts: self.receipts.clone(),
        }))
    }
}

struct FakeCameraDevice {
    steps: VecDeque<FakeCaptureStep>,
    close_fails: bool,
    closed: bool,
    receipts: mpsc::Sender<FakeReceipt>,
}

impl FakeCameraDevice {
    fn receipt(&self, receipt: FakeReceipt) {
        let _ = self.receipts.send(receipt);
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
        if self.close_fails {
            self.receipt(FakeReceipt::CloseFailed);
            Err(CameraAdapterError::CloseFailed)
        } else {
            self.receipt(FakeReceipt::Closed);
            Ok(())
        }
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
        let mut device = factory.start().unwrap();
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
            let mut device = factory.start().unwrap();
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
            factory.start(),
            Err(CameraAdapterError::InitializationFailed)
        ));

        let (factory, _) = FakeCameraFactory::scripted([FakeCaptureStep::Fail], true);
        let mut device = factory.start().unwrap();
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
        let mut device = factory.start().unwrap();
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
        let mut device = factory.start().unwrap();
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
