//! Production Video4Linux camera adapter.

use std::{collections::HashSet, io, path::Path};

use image::ImageFormat;
use v4l::{
    Device, Format, FourCC, Fraction,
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
const FRAME_RATE: u32 = 15;
const BUFFER_COUNT: u32 = 4;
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

fn video_index(path: &Path) -> Option<u32> {
    let suffix = path.to_str()?.strip_prefix("/dev/video")?;
    if !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

fn open_selected(
    device_id: &str,
    open: impl FnOnce(&str) -> io::Result<Device>,
) -> Result<Device, CameraOpenError> {
    if video_index(Path::new(device_id)).is_none() {
        return Err(CameraOpenError::DeviceNotFound);
    }
    open(device_id).map_err(|error| classify_initialization_error(error, "open_device"))
}

fn distinct_devices(
    mut candidates: Vec<(u32, Option<String>, CameraDeviceSummary)>,
) -> Vec<CameraDeviceSummary> {
    candidates.sort_by_key(|(index, _, _)| *index);
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter_map(|(_, location, summary)| {
            location
                .is_none_or(|key| seen.insert(key))
                .then_some(summary)
        })
        .collect()
}

fn verify_format(format: &Format) -> Result<(), CameraOpenError> {
    if format.width != WIDTH || format.height != HEIGHT || format.fourcc != mjpeg() {
        tracing::debug!(?format, "camera negotiated an unsupported format");
        return Err(CameraOpenError::UnsupportedMode);
    }
    Ok(())
}

fn verify_interval(interval: Fraction) -> Result<(), CameraOpenError> {
    if interval.numerator == 0
        || u64::from(interval.numerator) * u64::from(FRAME_RATE) != u64::from(interval.denominator)
    {
        tracing::debug!(?interval, "camera negotiated an unsupported frame interval");
        return Err(CameraOpenError::UnsupportedMode);
    }
    Ok(())
}

fn prime_buffers(mut queue: impl FnMut(usize) -> io::Result<()>) -> Result<(), CameraOpenError> {
    // v4l 0.14's first next() after explicit start() queues index 0 itself.
    for index in 1..BUFFER_COUNT as usize {
        if let Err(error) = queue(index) {
            // REQBUFS may grant fewer buffers than requested. Require at least one queued.
            if index > 1 && error.raw_os_error() == Some(libc::EINVAL) {
                break;
            }
            return Err(classify_initialization_error(error, "queue_buffer"));
        }
    }
    Ok(())
}

impl CameraDeviceFactory for V4lCameraFactory {
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        let candidates = context::enum_devices()
            .into_iter()
            .filter_map(|node| {
                let path = node.path();
                let index = video_index(path)?;
                let caps = Device::with_path(path)
                    .and_then(|device| device.query_caps())
                    .inspect_err(|error| {
                        tracing::warn!(
                            device = %path.display(),
                            %error,
                            "failed to query camera device capabilities"
                        );
                    })
                    .ok()?;
                if !supports_video_streaming(caps.capabilities) {
                    return None;
                }
                let location = if caps.bus.trim().is_empty() {
                    std::fs::canonicalize(format!("/sys/class/video4linux/video{index}/device"))
                        .ok()
                        .and_then(|path| path.into_os_string().into_string().ok())
                } else {
                    Some(caps.bus)
                };
                let device_id = path.to_str()?.to_owned();
                Some((
                    index,
                    location,
                    CameraDeviceSummary {
                        display_name: node.name().unwrap_or_else(|| device_id.clone()),
                        device_id,
                    },
                ))
            })
            .collect();
        let devices = distinct_devices(candidates);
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
        let device = open_selected(device_id, |path| Device::with_path(path))?;
        let mut format = device
            .format()
            .map_err(|error| classify_format_error(error, "get_format"))?;
        format.width = WIDTH;
        format.height = HEIGHT;
        format.fourcc = mjpeg();
        let applied = device
            .set_format(&format)
            .map_err(|error| classify_format_error(error, "set_format"))?;
        verify_format(&applied)?;
        let mut parameters = device
            .params()
            .map_err(|error| classify_format_error(error, "get_params"))?;
        parameters.interval.numerator = 1;
        parameters.interval.denominator = FRAME_RATE;
        let applied_parameters = device
            .set_params(&parameters)
            .map_err(|error| classify_format_error(error, "set_params"))?;
        verify_interval(applied_parameters.interval)?;
        // Setting the frame interval can also change the negotiated format.
        let negotiated = device
            .format()
            .map_err(|error| classify_format_error(error, "verify_format"))?;
        verify_format(&negotiated)?;

        let mut stream: Stream<'static> =
            Stream::with_buffers(&device, Type::VideoCapture, BUFFER_COUNT)
                .map_err(|error| classify_initialization_error(error, "create_stream"))?;
        prime_buffers(|index| CaptureStream::queue(&mut stream, index))?;
        stream
            .start()
            .map_err(|error| classify_initialization_error(error, "start_stream"))?;
        tracing::info!(
            device_id,
            format = %negotiated.fourcc,
            width = negotiated.width,
            height = negotiated.height,
            interval_num = applied_parameters.interval.numerator,
            interval_den = applied_parameters.interval.denominator,
            "V4L stream started"
        );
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
        let (bytes, metadata) = stream
            .next()
            .map_err(|_| CameraAdapterError::CaptureFailed)?;
        let captured_at = clock.now().map_err(CameraAdapterError::ClockFailed)?;
        let bytes = bytes.get(..metadata.bytesused as usize).ok_or(
            CameraAdapterError::ConversionFailed(PixelConversionError::InvalidBufferLength),
        )?;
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
        // v4l 0.14 Drop issues STREAMOFF and tolerates ENODEV on unplug.
        // Calling stop here too would issue STREAMOFF twice.
        drop(self.stream.take());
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
    fn same_name_cameras_remain_selectable_once_per_location() {
        let candidate = |index, bus: &str| {
            (
                index,
                Some(bus.to_owned()),
                CameraDeviceSummary {
                    device_id: format!("/dev/video{index}"),
                    display_name: "USB Camera".into(),
                },
            )
        };
        let devices = distinct_devices(vec![
            candidate(10, "usb-1-2"),
            candidate(4, "usb-1-3"),
            candidate(2, "usb-1-2"),
        ]);
        assert_eq!(
            devices
                .iter()
                .map(|device| device.device_id.as_str())
                .collect::<Vec<_>>(),
            ["/dev/video2", "/dev/video4"]
        );
    }

    #[test]
    fn unavailable_selection_does_not_fall_back() {
        let result = open_selected("/dev/video7", |path| {
            assert_eq!(path, "/dev/video7");
            Err(io::Error::from_raw_os_error(libc::ENOENT))
        });
        assert!(matches!(result, Err(CameraOpenError::DeviceNotFound)));
    }

    #[test]
    fn only_fixed_format_and_equivalent_intervals_are_supported() {
        assert_eq!(verify_format(&Format::new(1280, 720, mjpeg())), Ok(()));
        for format in [
            Format::new(640, 720, mjpeg()),
            Format::new(1280, 480, mjpeg()),
            Format::new(1280, 720, FourCC::new(b"YUYV")),
        ] {
            assert_eq!(
                verify_format(&format),
                Err(CameraOpenError::UnsupportedMode)
            );
        }
        for (n, d) in [(1, 15), (100, 1500)] {
            assert_eq!(verify_interval(Fraction::new(n, d)), Ok(()));
        }
        for (n, d) in [(0, 0), (1, 0), (1, 10), (1, 30), (100, 1501), (u32::MAX, 1)] {
            assert_eq!(
                verify_interval(Fraction::new(n, d)),
                Err(CameraOpenError::UnsupportedMode)
            );
        }
    }

    #[test]
    fn reduced_buffer_count_requires_a_queued_buffer_before_start() {
        let queue_until = |count| {
            prime_buffers(|index| {
                if index < count {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(libc::EINVAL))
                }
            })
        };
        assert_eq!(
            queue_until(1),
            Err(CameraOpenError::BackendInitializationFailed)
        );
        assert_eq!(queue_until(2), Ok(()));
        assert_eq!(
            prime_buffers(|_| Err(io::Error::from_raw_os_error(libc::ENODEV))),
            Err(CameraOpenError::DeviceNotFound)
        );
    }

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
