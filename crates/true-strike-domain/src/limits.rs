//! Fixed deployment limits for canonical frames.

pub const MAX_FRAME_WIDTH: u64 = 1280;
pub const MAX_FRAME_HEIGHT: u64 = 720;
pub const RGB_CHANNELS: u64 = 3;
pub const MAX_FRAME_PIXELS: u64 = MAX_FRAME_WIDTH * MAX_FRAME_HEIGHT;
pub const MAX_RGB_FRAME_BYTES: u64 = MAX_FRAME_PIXELS * RGB_CHANNELS;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ValidatedFrameLimits {
    pub pixels: u64,
    pub rgb_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameLimitsError {
    ZeroFrameWidth,
    ZeroFrameHeight,
    FramePixelCountOverflow,
    FramePixelCountExceedsI64,
    PixelIntensitySumOverflow,
    RgbByteLengthOverflow,
    PlatformMemoryIndexOverflow,
}

/// Validates the fixed frame limits and returns capacities safe for the current platform.
pub fn validate_frame_limits() -> Result<ValidatedFrameLimits, FrameLimitsError> {
    validate_limits(MAX_FRAME_WIDTH, MAX_FRAME_HEIGHT, usize::MAX)
}

fn validate_limits(
    width: u64,
    height: u64,
    platform_index_max: usize,
) -> Result<ValidatedFrameLimits, FrameLimitsError> {
    if width == 0 {
        return Err(FrameLimitsError::ZeroFrameWidth);
    }
    if height == 0 {
        return Err(FrameLimitsError::ZeroFrameHeight);
    }
    let pixels = width
        .checked_mul(height)
        .ok_or(FrameLimitsError::FramePixelCountOverflow)?;
    if pixels > i64::MAX as u64 {
        return Err(FrameLimitsError::FramePixelCountExceedsI64);
    }
    255_u64
        .checked_mul(pixels)
        .ok_or(FrameLimitsError::PixelIntensitySumOverflow)?;
    let rgb_bytes = pixels
        .checked_mul(RGB_CHANNELS)
        .ok_or(FrameLimitsError::RgbByteLengthOverflow)?;
    let rgb_bytes =
        usize::try_from(rgb_bytes).map_err(|_| FrameLimitsError::PlatformMemoryIndexOverflow)?;
    if rgb_bytes > platform_index_max {
        return Err(FrameLimitsError::PlatformMemoryIndexOverflow);
    }
    Ok(ValidatedFrameLimits { pixels, rgb_bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_limits_have_expected_safe_capacities() {
        assert_eq!(
            validate_frame_limits(),
            Ok(ValidatedFrameLimits {
                pixels: 921_600,
                rgb_bytes: 2_764_800,
            })
        );
    }

    #[test]
    fn validation_preserves_arithmetic_error_order() {
        assert_eq!(
            validate_limits(0, 0, usize::MAX),
            Err(FrameLimitsError::ZeroFrameWidth)
        );
        assert_eq!(
            validate_limits(u64::MAX, 2, usize::MAX),
            Err(FrameLimitsError::FramePixelCountOverflow)
        );
        assert_eq!(
            validate_limits(i64::MAX as u64 + 1, 1, usize::MAX),
            Err(FrameLimitsError::FramePixelCountExceedsI64)
        );
        assert_eq!(
            validate_limits(i64::MAX as u64, 1, usize::MAX),
            Err(FrameLimitsError::PixelIntensitySumOverflow)
        );
        assert_eq!(
            validate_limits(1, 1, 2),
            Err(FrameLimitsError::PlatformMemoryIndexOverflow)
        );
    }
}
