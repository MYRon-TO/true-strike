//! Production Video4Linux camera adapter.

use std::io;

use image::ImageFormat;
use v4l::{
    Device, FourCC,
    buffer::Type,
    capability::Flags,
    context,
    io::{
        mmap::Stream,
        traits::{CaptureStream, Stream as StreamTrait},
    },
    video::Capture,
};

use true_strike_application::camera::adapter::{
    CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraDeviceSummary,
    CameraEnumerationError, CameraOpenError, CapturedImage, PixelConversionError,
};
use true_strike_domain::time::UtcClock;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FRAME_RATE: u32 = 30;
const MAX_LOGGED_DEVICES: usize = 16;
fn mjpeg() -> FourCC {
    FourCC::new(b"MJPG")
}

#[derive(Debug, Default)]
pub struct V4lCameraFactory;

impl V4lCameraFactory {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

/// Deprecated source-compatible name for the former backend-branded factory.
#[deprecated(since = "0.1.0", note = "use V4lCameraFactory")]
pub type NokhwaCameraFactory = V4lCameraFactory;

fn supports_video_streaming(flags: Flags) -> bool {
    flags.contains(Flags::VIDEO_CAPTURE | Flags::STREAMING)
}
impl CameraDeviceFactory for V4lCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        let mut devices: Vec<_> = context::enum_devices()
            .into_iter()
            .filter(|node| {
                let path = node.path();
                match Device::with_path(path).and_then(|device| device.query_caps()) {
                    Ok(caps) => supports_video_streaming(caps.capabilities),
                    Err(error) => {
                        tracing::warn!(
                            device = %path.display(),
                            %error,
                            "failed to query camera device capabilities"
                        );
                        false
                    }
                }
            })
            .map(|node| CameraDeviceSummary {
                device_id: node.path().to_string_lossy().into_owned(),
                display_name: node
                    .name()
                    .unwrap_or_else(|| node.path().display().to_string()),
            })
            .collect();
        devices.sort_by(|left, right| left.device_id.cmp(&right.device_id));
        let summaries: Vec<_> = devices
            .iter()
            .take(MAX_LOGGED_DEVICES)
            .map(|device| (&device.device_id, &device.display_name))
            .collect();
        tracing::debug!(
            device_count = devices.len(),
            logged_device_count = summaries.len(),
            devices = ?summaries,
            "completed camera device enumeration"
        );
        Ok(devices)
    }

    fn open(&self, device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        let device = Device::with_path(device_id)
            .map_err(|error| classify_initialization_error(error, "open_device"))?;
        let mut format = device
            .format()
            .map_err(|error| classify_format_error(error, "get_format"))?;
        format.width = WIDTH;
        format.height = HEIGHT;
        format.fourcc = mjpeg();
        let applied = device
            .set_format(&format)
            .map_err(|error| classify_format_error(error, "set_format"))?;
        if applied.width != WIDTH || applied.height != HEIGHT || applied.fourcc != mjpeg() {
            return Err(CameraOpenError::UnsupportedMode);
        }
        let mut parameters = device
            .params()
            .map_err(|error| classify_format_error(error, "get_params"))?;
        parameters.interval.numerator = 1;
        parameters.interval.denominator = FRAME_RATE;
        let applied_parameters = device
            .set_params(&parameters)
            .map_err(|error| classify_format_error(error, "set_params"))?;
        if applied_parameters.interval.numerator != 1
            || applied_parameters.interval.denominator != FRAME_RATE
        {
            return Err(CameraOpenError::UnsupportedMode);
        }

        let mut stream: Stream<'static> = Stream::with_buffers(&device, Type::VideoCapture, 4)
            .map_err(|error| classify_initialization_error(error, "create_stream"))?;
        stream
            .start()
            .map_err(|error| classify_initialization_error(error, "start_stream"))?;
        drop(device);
        Ok(Box::new(V4lCamera {
            stream: Some(stream),
        }))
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

fn classify_initialization_error(error: io::Error, stage: &'static str) -> CameraOpenError {
    tracing::debug!(stage, raw_errno = ?error.raw_os_error(), error = %error, "camera initialization operation failed");
    classify_errno(&error, CameraOpenError::BackendInitializationFailed)
}

fn classify_format_error(error: io::Error, stage: &'static str) -> CameraOpenError {
    let fallback = match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOTTY) => CameraOpenError::UnsupportedMode,
        _ => CameraOpenError::BackendInitializationFailed,
    };
    tracing::debug!(stage, raw_errno = ?error.raw_os_error(), error = %error, "camera format or parameter operation failed");
    classify_errno(&error, fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumeration_requires_streaming_video_capture() {
        assert!(supports_video_streaming(
            Flags::VIDEO_CAPTURE | Flags::STREAMING
        ));
        assert!(!supports_video_streaming(
            Flags::META_CAPTURE | Flags::STREAMING
        ));
        assert!(!supports_video_streaming(Flags::VIDEO_CAPTURE));
    }

    #[test]
    fn errno_mapping_is_structural_and_covers_stable_open_errors() {
        assert_eq!(
            classify_format_error(io::Error::from_raw_os_error(libc::EINVAL), "test"),
            CameraOpenError::UnsupportedMode
        );
        assert_eq!(
            classify_format_error(io::Error::from_raw_os_error(libc::EIO), "test"),
            CameraOpenError::BackendInitializationFailed
        );
        for classify in [classify_initialization_error, classify_format_error] {
            assert_eq!(
                classify(io::Error::from_raw_os_error(libc::EBUSY), "test"),
                CameraOpenError::DeviceBusy
            );
            assert_eq!(
                classify(io::Error::from_raw_os_error(libc::ENOENT), "test"),
                CameraOpenError::DeviceNotFound
            );
            assert_eq!(
                classify(io::Error::from_raw_os_error(libc::ENODEV), "test"),
                CameraOpenError::DeviceNotFound
            );
        }
        assert_eq!(
            classify_initialization_error(io::Error::other("device busy"), "test"),
            CameraOpenError::BackendInitializationFailed
        );
        assert_eq!(
            classify_format_error(io::Error::other("invalid argument"), "test"),
            CameraOpenError::BackendInitializationFailed
        );
    }
}
