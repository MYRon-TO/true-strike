//! SDK-independent camera device and pixel conversion boundary.

use crate::{
    config::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH},
    domain::time::{UtcClock, UtcClockError, UtcTimestamp},
};

/// Immutable camera identity returned by enumeration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CameraDeviceSummary {
    pub device_id: String,
    pub display_name: String,
}

/// Stable failures produced while enumerating camera devices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraEnumerationError {
    BackendInitializationFailed,
}

/// Stable business classification for opening a camera session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraOpenError {
    DeviceNotFound,
    DeviceBusy,
    UnsupportedMode,
    BackendInitializationFailed,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapturedImage {
    pub captured_at: UtcTimestamp,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraAdapterError {
    InitializationFailed,
    CaptureFailed,
    ClockFailed(UtcClockError),
    ConversionFailed(PixelConversionError),
    CloseFailed,
    ScriptExhausted,
}

pub trait CameraDeviceFactory: Send + Sync {
    /// Enumerates immutable summaries without opening a capture stream.
    fn enumerate(&self) -> Result<Vec<CameraDeviceSummary>, CameraEnumerationError> {
        Ok(Vec::new())
    }

    /// Opens the selected device and starts its capture stream on the calling thread.
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        self.start()
            .map_err(|_| CameraOpenError::BackendInitializationFailed)
    }

    /// Transitional entry point for callers migrated in WU2.
    #[doc(hidden)]
    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        self.open("camera-0")
            .map_err(|_| CameraAdapterError::InitializationFailed)
    }
}

pub trait CameraDevice {
    /// Obtains one complete SDK image, reads `clock` once, then converts and copies it.
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError>;

    /// Stops the stream and closes the device on its owning thread.
    fn close(&mut self) -> Result<(), CameraAdapterError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "reserved for the planned production adapter")
)]
pub(crate) enum SourcePixelFormat {
    Rgb8,
    Bgr8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelConversionError {
    ZeroDimension,
    DimensionTooLarge,
    ArithmeticOverflow,
    InvalidStride,
    InvalidBufferLength,
}
pub(crate) fn convert_to_packed_rgb8(
    width: u32,
    height: u32,
    stride: usize,
    format: SourcePixelFormat,
    source: &[u8],
) -> Result<Vec<u8>, PixelConversionError> {
    if width == 0 || height == 0 {
        return Err(PixelConversionError::ZeroDimension);
    }
    if u64::from(width) > MAX_FRAME_WIDTH || u64::from(height) > MAX_FRAME_HEIGHT {
        return Err(PixelConversionError::DimensionTooLarge);
    }

    let width = usize::try_from(width).map_err(|_| PixelConversionError::ArithmeticOverflow)?;
    let height = usize::try_from(height).map_err(|_| PixelConversionError::ArithmeticOverflow)?;
    let row_bytes = width
        .checked_mul(3)
        .ok_or(PixelConversionError::ArithmeticOverflow)?;
    if stride < row_bytes {
        return Err(PixelConversionError::InvalidStride);
    }
    let source_len = stride
        .checked_mul(height)
        .ok_or(PixelConversionError::ArithmeticOverflow)?;
    if source.len() != source_len {
        return Err(PixelConversionError::InvalidBufferLength);
    }
    let output_len = row_bytes
        .checked_mul(height)
        .ok_or(PixelConversionError::ArithmeticOverflow)?;
    let mut output = Vec::with_capacity(output_len);

    for row in source.chunks_exact(stride) {
        let pixels = &row[..row_bytes];
        match format {
            SourcePixelFormat::Rgb8 => output.extend_from_slice(pixels),
            SourcePixelFormat::Bgr8 => {
                for pixel in pixels.chunks_exact(3) {
                    output.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                }
            }
        }
    }
    Ok(output)
}
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "reserved for the planned production adapter")
)]
pub(crate) fn captured_image_from_source(
    captured_at: UtcTimestamp,
    width: u32,
    height: u32,
    stride: usize,
    format: SourcePixelFormat,
    source: &[u8],
) -> Result<CapturedImage, CameraAdapterError> {
    Ok(CapturedImage {
        captured_at,
        width,
        height,
        pixels: convert_to_packed_rgb8(width, height, stride, format, source)
            .map_err(CameraAdapterError::ConversionFailed)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_rgb_bgr_and_padded_rows() {
        assert_eq!(
            convert_to_packed_rgb8(2, 1, 6, SourcePixelFormat::Rgb8, &[1, 2, 3, 4, 5, 6]),
            Ok(vec![1, 2, 3, 4, 5, 6])
        );
        assert_eq!(
            convert_to_packed_rgb8(2, 1, 6, SourcePixelFormat::Bgr8, &[3, 2, 1, 6, 5, 4]),
            Ok(vec![1, 2, 3, 4, 5, 6])
        );
        assert_eq!(
            convert_to_packed_rgb8(
                1,
                2,
                5,
                SourcePixelFormat::Bgr8,
                &[3, 2, 1, 99, 99, 6, 5, 4, 88, 88]
            ),
            Ok(vec![1, 2, 3, 4, 5, 6])
        );
    }

    #[test]
    fn output_owns_pixels_independently_of_source() {
        let mut source = vec![1, 2, 3];
        let output = convert_to_packed_rgb8(1, 1, 3, SourcePixelFormat::Rgb8, &source).unwrap();
        source.fill(9);
        assert_eq!(output, [1, 2, 3]);
    }

    #[test]
    fn rejects_every_invalid_shape_without_partial_output() {
        let cases = [
            convert_to_packed_rgb8(0, 1, 3, SourcePixelFormat::Rgb8, &[0; 3]),
            convert_to_packed_rgb8(1, 0, 3, SourcePixelFormat::Rgb8, &[]),
            convert_to_packed_rgb8(1281, 1, 3843, SourcePixelFormat::Rgb8, &[]),
            convert_to_packed_rgb8(1, 721, 3, SourcePixelFormat::Rgb8, &[]),
            convert_to_packed_rgb8(2, 1, 5, SourcePixelFormat::Rgb8, &[0; 5]),
            convert_to_packed_rgb8(1, 2, 4, SourcePixelFormat::Rgb8, &[0; 7]),
            convert_to_packed_rgb8(1, 1, usize::MAX, SourcePixelFormat::Rgb8, &[]),
        ];
        assert!(cases.into_iter().all(|result| result.is_err()));
    }
}
