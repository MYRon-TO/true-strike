//! Production Video4Linux adapter. The public type name is retained for compatibility.

use std::io;

use image::ImageFormat;
use v4l::{
    Device, FourCC,
    buffer::Type,
    context,
    io::{
        mmap::Stream,
        traits::{CaptureStream, Stream as StreamTrait},
    },
    video::Capture,
};

use super::adapter::{
    CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraDeviceSummary,
    CameraEnumerationError, CameraOpenError, CapturedImage, PixelConversionError,
};
use crate::domain::time::UtcClock;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FRAME_RATE: u32 = 30;
fn mjpeg() -> FourCC {
    FourCC::new(b"MJPG")
}

#[derive(Debug, Default)]
pub struct NokhwaCameraFactory;

impl NokhwaCameraFactory {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl CameraDeviceFactory for NokhwaCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        let mut devices: Vec<_> = context::enum_devices()
            .into_iter()
            .map(|node| CameraDeviceSummary {
                device_id: node.path().to_string_lossy().into_owned(),
                display_name: node
                    .name()
                    .unwrap_or_else(|| node.path().display().to_string()),
            })
            .collect();
        devices.sort_by(|left, right| left.device_id.cmp(&right.device_id));
        Ok(devices)
    }

    fn open(&self, device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        let device = Device::with_path(device_id).map_err(classify_initialization_error)?;
        let mut format = device.format().map_err(classify_initialization_error)?;
        format.width = WIDTH;
        format.height = HEIGHT;
        format.fourcc = mjpeg();
        let applied = device.set_format(&format).map_err(classify_format_error)?;
        if applied.width != WIDTH || applied.height != HEIGHT || applied.fourcc != mjpeg() {
            return Err(CameraOpenError::UnsupportedMode);
        }
        let mut parameters = device.params().map_err(classify_initialization_error)?;
        parameters.interval.numerator = 1;
        parameters.interval.denominator = FRAME_RATE;
        let applied_parameters = device
            .set_params(&parameters)
            .map_err(classify_format_error)?;
        if applied_parameters.interval.numerator != 1
            || applied_parameters.interval.denominator != FRAME_RATE
        {
            return Err(CameraOpenError::UnsupportedMode);
        }

        let mut stream: Stream<'static> = Stream::with_buffers(&device, Type::VideoCapture, 4)
            .map_err(classify_initialization_error)?;
        stream.start().map_err(classify_initialization_error)?;
        drop(device);
        Ok(Box::new(V4lCamera {
            stream: Some(stream),
        }))
    }

    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        self.open("/dev/video0")
            .map_err(|_| CameraAdapterError::InitializationFailed)
    }
}

struct V4lCamera {
    stream: Option<Stream<'static>>,
}

impl CameraDevice for V4lCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let stream = self
            .stream
            .as_mut()
            .ok_or(CameraAdapterError::CaptureFailed)?;
        let (bytes, _) = stream
            .next()
            .map_err(|_| CameraAdapterError::CaptureFailed)?;
        let captured_at = clock.now().map_err(CameraAdapterError::ClockFailed)?;
        let decoded = image::load_from_memory_with_format(bytes, ImageFormat::Jpeg)
            .map_err(|_| {
                CameraAdapterError::ConversionFailed(PixelConversionError::InvalidBufferLength)
            })?
            .to_rgb8();
        if decoded.width() != WIDTH || decoded.height() != HEIGHT {
            return Err(CameraAdapterError::ConversionFailed(
                PixelConversionError::InvalidBufferLength,
            ));
        }
        Ok(CapturedImage {
            captured_at,
            width: WIDTH,
            height: HEIGHT,
            pixels: decoded.into_raw(),
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        if let Some(mut stream) = self.stream.take() {
            stream.stop().map_err(|_| CameraAdapterError::CloseFailed)?;
        }
        Ok(())
    }
}

fn classify_errno(error: &io::Error, fallback: CameraOpenError) -> CameraOpenError {
    match error.raw_os_error() {
        Some(libc::EBUSY) => CameraOpenError::DeviceBusy,
        Some(libc::ENOENT | libc::ENODEV) => CameraOpenError::DeviceNotFound,
        _ => fallback,
    }
}

fn classify_initialization_error(error: io::Error) -> CameraOpenError {
    classify_errno(&error, CameraOpenError::BackendInitializationFailed)
}

fn classify_format_error(error: io::Error) -> CameraOpenError {
    classify_errno(&error, CameraOpenError::UnsupportedMode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errno_mapping_is_structural_and_covers_stable_open_errors() {
        assert_eq!(
            classify_initialization_error(io::Error::from_raw_os_error(libc::EBUSY)),
            CameraOpenError::DeviceBusy
        );
        assert_eq!(
            classify_initialization_error(io::Error::from_raw_os_error(libc::ENOENT)),
            CameraOpenError::DeviceNotFound
        );
        assert_eq!(
            classify_initialization_error(io::Error::from_raw_os_error(libc::ENODEV)),
            CameraOpenError::DeviceNotFound
        );
        assert_eq!(
            classify_format_error(io::Error::from_raw_os_error(libc::EINVAL)),
            CameraOpenError::UnsupportedMode
        );
        assert_eq!(
            classify_initialization_error(io::Error::other("any diagnostic text")),
            CameraOpenError::BackendInitializationFailed
        );
        assert_eq!(
            classify_initialization_error(io::Error::other("device busy")),
            CameraOpenError::BackendInitializationFailed
        );
    }
}
