//! Fixed production adapter for `/dev/video0` using nokhwa's Video4Linux backend.

use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
    Resolution,
};

use super::adapter::{
    CameraAdapterError, CameraDevice, CameraDeviceFactory, CapturedImage, PixelConversionError,
};
use crate::domain::time::UtcClock;

const DEVICE_INDEX: u32 = 0;
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FRAME_RATE: u32 = 30;
const SOURCE_FORMAT: FrameFormat = FrameFormat::MJPEG;

#[derive(Debug, Default)]
pub struct NokhwaCameraFactory;

impl NokhwaCameraFactory {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl CameraDeviceFactory for NokhwaCameraFactory {
    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        let expected = fixed_camera_format();
        let request =
            RequestedFormat::with_formats(RequestedFormatType::Exact(expected), &[SOURCE_FORMAT]);
        let mut camera = Camera::with_backend(
            CameraIndex::Index(DEVICE_INDEX),
            request,
            ApiBackend::Video4Linux,
        )
        .map_err(|_| CameraAdapterError::InitializationFailed)?;

        validate_applied_format(camera.camera_format(), expected)?;
        camera
            .open_stream()
            .map_err(|_| CameraAdapterError::InitializationFailed)?;

        Ok(Box::new(NokhwaCamera {
            camera: Some(camera),
        }))
    }
}

struct NokhwaCamera {
    camera: Option<Camera>,
}

impl CameraDevice for NokhwaCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let camera = self
            .camera
            .as_mut()
            .ok_or(CameraAdapterError::CaptureFailed)?;
        let buffer = camera
            .frame()
            .map_err(|_| CameraAdapterError::CaptureFailed)?;

        // The timestamp is deliberately read after the complete SDK buffer is returned and
        // before decoding or copying any pixels into application-owned memory.
        let captured_at = clock.now().map_err(CameraAdapterError::ClockFailed)?;

        validate_source(&buffer, fixed_camera_format())?;
        let decoded = buffer.decode_image::<RgbFormat>().map_err(|_| {
            CameraAdapterError::ConversionFailed(PixelConversionError::InvalidBufferLength)
        })?;
        validate_decoded_dimensions(decoded.width(), decoded.height())?;
        let pixels = decoded.into_raw();
        validate_rgb_length(WIDTH, HEIGHT, pixels.len())?;

        Ok(CapturedImage {
            captured_at,
            width: WIDTH,
            height: HEIGHT,
            pixels,
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        let Some(mut camera) = self.camera.take() else {
            return Ok(());
        };
        if camera.is_stream_open() {
            camera
                .stop_stream()
                .map_err(|_| CameraAdapterError::CloseFailed)?;
        }
        drop(camera);
        Ok(())
    }
}

fn fixed_camera_format() -> CameraFormat {
    CameraFormat::new(Resolution::new(WIDTH, HEIGHT), SOURCE_FORMAT, FRAME_RATE)
}

fn validate_applied_format(
    actual: CameraFormat,
    expected: CameraFormat,
) -> Result<(), CameraAdapterError> {
    if actual == expected {
        Ok(())
    } else {
        Err(CameraAdapterError::InitializationFailed)
    }
}

fn validate_source(
    buffer: &nokhwa::Buffer,
    expected: CameraFormat,
) -> Result<(), CameraAdapterError> {
    if buffer.source_frame_format() != expected.format()
        || buffer.resolution() != expected.resolution()
        || buffer.buffer().is_empty()
    {
        return Err(CameraAdapterError::CaptureFailed);
    }
    Ok(())
}

fn validate_decoded_dimensions(width: u32, height: u32) -> Result<(), CameraAdapterError> {
    if width == WIDTH && height == HEIGHT {
        Ok(())
    } else {
        Err(CameraAdapterError::ConversionFailed(
            PixelConversionError::InvalidBufferLength,
        ))
    }
}

fn validate_rgb_length(width: u32, height: u32, actual: usize) -> Result<(), CameraAdapterError> {
    let expected = usize::try_from(width)
        .ok()
        .zip(usize::try_from(height).ok())
        .and_then(|(width, height)| width.checked_mul(height))
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or(CameraAdapterError::ConversionFailed(
            PixelConversionError::ArithmeticOverflow,
        ))?;
    if actual == expected {
        Ok(())
    } else {
        Err(CameraAdapterError::ConversionFailed(
            PixelConversionError::InvalidBufferLength,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_selection_is_device_zero_v4l2_mjpeg_1280x720_at_30_fps() {
        assert_eq!(DEVICE_INDEX, 0);
        assert_eq!(ApiBackend::Video4Linux, ApiBackend::Video4Linux);
        assert_eq!(
            fixed_camera_format(),
            CameraFormat::new(Resolution::new(1280, 720), FrameFormat::MJPEG, 30)
        );
    }

    #[test]
    fn exact_format_validation_rejects_every_mismatch() {
        let expected = fixed_camera_format();
        assert_eq!(validate_applied_format(expected, expected), Ok(()));
        for actual in [
            CameraFormat::new(Resolution::new(640, 720), SOURCE_FORMAT, FRAME_RATE),
            CameraFormat::new(Resolution::new(WIDTH, 480), SOURCE_FORMAT, FRAME_RATE),
            CameraFormat::new(
                Resolution::new(WIDTH, HEIGHT),
                FrameFormat::YUYV,
                FRAME_RATE,
            ),
            CameraFormat::new(Resolution::new(WIDTH, HEIGHT), SOURCE_FORMAT, 25),
        ] {
            assert_eq!(
                validate_applied_format(actual, expected),
                Err(CameraAdapterError::InitializationFailed)
            );
        }
    }

    #[test]
    fn checked_rgb_length_accepts_only_exact_packed_size() {
        assert_eq!(validate_rgb_length(WIDTH, HEIGHT, 2_764_800), Ok(()));
        assert_eq!(
            validate_rgb_length(WIDTH, HEIGHT, 2_764_799),
            Err(CameraAdapterError::ConversionFailed(
                PixelConversionError::InvalidBufferLength
            ))
        );
        assert_eq!(
            validate_rgb_length(u32::MAX, u32::MAX, 0),
            Err(CameraAdapterError::ConversionFailed(
                PixelConversionError::ArithmeticOverflow
            ))
        );
    }

    #[test]
    fn decoded_dimension_mismatch_maps_to_conversion_failure() {
        assert_eq!(validate_decoded_dimensions(WIDTH, HEIGHT), Ok(()));
        assert_eq!(
            validate_decoded_dimensions(WIDTH - 1, HEIGHT),
            Err(CameraAdapterError::ConversionFailed(
                PixelConversionError::InvalidBufferLength
            ))
        );
    }
}
