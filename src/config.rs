//! Fixed application configuration and startup validation.

use std::time::Duration;

pub const MAX_FRAME_WIDTH: u64 = 1280;
pub const MAX_FRAME_HEIGHT: u64 = 720;
pub const INSPECTION_EXECUTION_TIMEOUT: Duration = Duration::from_secs(30);
pub const INSPECTION_CANCELLATION_GRACE_PERIOD: Duration = Duration::from_secs(10);
pub const CAMERA_STOP_DEADLINE: Duration = Duration::from_secs(10);
pub const INSPECTION_WORKER_SHUTDOWN_DEADLINE: Duration = Duration::from_secs(10);
pub const INSPECTION_ACTOR_SHUTDOWN_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppConfig {
    pub max_frame_width: u64,
    pub max_frame_height: u64,
    pub inspection_execution_timeout: Duration,
    pub inspection_cancellation_grace_period: Duration,
    pub camera_stop_deadline: Duration,
    pub inspection_worker_shutdown_deadline: Duration,
    pub inspection_actor_shutdown_deadline: Duration,
}

impl AppConfig {
    #[must_use]
    pub const fn fixed() -> Self {
        Self {
            max_frame_width: MAX_FRAME_WIDTH,
            max_frame_height: MAX_FRAME_HEIGHT,
            inspection_execution_timeout: INSPECTION_EXECUTION_TIMEOUT,
            inspection_cancellation_grace_period: INSPECTION_CANCELLATION_GRACE_PERIOD,
            camera_stop_deadline: CAMERA_STOP_DEADLINE,
            inspection_worker_shutdown_deadline: INSPECTION_WORKER_SHUTDOWN_DEADLINE,
            inspection_actor_shutdown_deadline: INSPECTION_ACTOR_SHUTDOWN_DEADLINE,
        }
    }

    /// Validates all fixed deployment limits before runtime resources are created.
    pub fn validate(&self) -> Result<ValidatedFrameLimits, ConfigError> {
        if self.max_frame_width == 0 {
            return Err(ConfigError::ZeroFrameWidth);
        }
        if self.max_frame_height == 0 {
            return Err(ConfigError::ZeroFrameHeight);
        }
        validate_duration(
            self.inspection_execution_timeout,
            ConfigError::ZeroInspectionExecutionTimeout,
        )?;
        validate_duration(
            self.inspection_cancellation_grace_period,
            ConfigError::ZeroInspectionCancellationGracePeriod,
        )?;
        validate_duration(
            self.camera_stop_deadline,
            ConfigError::ZeroCameraStopDeadline,
        )?;
        validate_duration(
            self.inspection_worker_shutdown_deadline,
            ConfigError::ZeroInspectionWorkerShutdownDeadline,
        )?;
        validate_duration(
            self.inspection_actor_shutdown_deadline,
            ConfigError::ZeroInspectionActorShutdownDeadline,
        )?;
        if self.inspection_cancellation_grace_period > self.inspection_execution_timeout {
            return Err(ConfigError::CancellationGraceExceedsExecutionTimeout);
        }

        let pixels = self
            .max_frame_width
            .checked_mul(self.max_frame_height)
            .ok_or(ConfigError::FramePixelCountOverflow)?;
        if pixels > i64::MAX as u64 {
            return Err(ConfigError::FramePixelCountExceedsI64);
        }
        255_u64
            .checked_mul(pixels)
            .ok_or(ConfigError::PixelIntensitySumOverflow)?;
        let platform_index_max = u64::try_from(usize::MAX).unwrap_or(u64::MAX);
        let rgb_bytes = checked_rgb_byte_length(pixels, platform_index_max)?;
        let rgb_bytes =
            usize::try_from(rgb_bytes).map_err(|_| ConfigError::PlatformMemoryIndexOverflow)?;

        Ok(ValidatedFrameLimits { pixels, rgb_bytes })
    }
}

fn validate_duration(duration: Duration, error: ConfigError) -> Result<(), ConfigError> {
    if duration.is_zero() {
        Err(error)
    } else {
        Ok(())
    }
}

/// Checks RGB sizing against an explicit platform-index bound.
///
/// Production passes the target's `usize::MAX`; accepting the bound explicitly lets tests
/// exercise narrower target widths without constructing unreachable `AppConfig` states.
fn checked_rgb_byte_length(pixels: u64, platform_index_max: u64) -> Result<u64, ConfigError> {
    let rgb_bytes = pixels
        .checked_mul(3)
        .ok_or(ConfigError::RgbByteLengthOverflow)?;
    if rgb_bytes > platform_index_max {
        return Err(ConfigError::PlatformMemoryIndexOverflow);
    }
    Ok(rgb_bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ValidatedFrameLimits {
    pub pixels: u64,
    pub rgb_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigError {
    ZeroFrameWidth,
    ZeroFrameHeight,
    ZeroInspectionExecutionTimeout,
    ZeroInspectionCancellationGracePeriod,
    ZeroCameraStopDeadline,
    ZeroInspectionWorkerShutdownDeadline,
    ZeroInspectionActorShutdownDeadline,
    CancellationGraceExceedsExecutionTimeout,
    FramePixelCountOverflow,
    FramePixelCountExceedsI64,
    PixelIntensitySumOverflow,
    RgbByteLengthOverflow,
    PlatformMemoryIndexOverflow,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "invalid fixed application configuration: {self:?}"
        )
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_invalid(
        mut config: AppConfig,
        change: impl FnOnce(&mut AppConfig),
        error: ConfigError,
    ) {
        change(&mut config);
        assert_eq!(config.validate(), Err(error));
    }

    #[test]
    fn fixed_configuration_matches_approved_values() {
        let config = AppConfig::fixed();
        assert_eq!(
            (config.max_frame_width, config.max_frame_height),
            (1280, 720)
        );
        assert_eq!(config.inspection_execution_timeout, Duration::from_secs(30));
        assert_eq!(
            config.inspection_cancellation_grace_period,
            Duration::from_secs(10)
        );
        assert_eq!(config.camera_stop_deadline, Duration::from_secs(10));
        assert_eq!(
            config.inspection_worker_shutdown_deadline,
            Duration::from_secs(10)
        );
        assert_eq!(
            config.inspection_actor_shutdown_deadline,
            Duration::from_secs(10)
        );
        assert_eq!(
            config.validate(),
            Ok(ValidatedFrameLimits {
                pixels: 921_600,
                rgb_bytes: 2_764_800,
            })
        );
    }

    #[test]
    fn rejects_zero_dimensions() {
        assert_invalid(
            AppConfig::fixed(),
            |c| c.max_frame_width = 0,
            ConfigError::ZeroFrameWidth,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| c.max_frame_height = 0,
            ConfigError::ZeroFrameHeight,
        );
    }

    #[test]
    fn rejects_each_zero_duration() {
        assert_invalid(
            AppConfig::fixed(),
            |c| c.inspection_execution_timeout = Duration::ZERO,
            ConfigError::ZeroInspectionExecutionTimeout,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| c.inspection_cancellation_grace_period = Duration::ZERO,
            ConfigError::ZeroInspectionCancellationGracePeriod,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| c.camera_stop_deadline = Duration::ZERO,
            ConfigError::ZeroCameraStopDeadline,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| c.inspection_worker_shutdown_deadline = Duration::ZERO,
            ConfigError::ZeroInspectionWorkerShutdownDeadline,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| c.inspection_actor_shutdown_deadline = Duration::ZERO,
            ConfigError::ZeroInspectionActorShutdownDeadline,
        );
    }

    #[test]
    fn rejects_cancellation_grace_beyond_execution_boundary() {
        assert_invalid(
            AppConfig::fixed(),
            |c| c.inspection_cancellation_grace_period = Duration::from_secs(31),
            ConfigError::CancellationGraceExceedsExecutionTimeout,
        );
    }

    #[test]
    fn rejects_unsafe_frame_arithmetic() {
        assert_invalid(
            AppConfig::fixed(),
            |c| {
                c.max_frame_width = u64::MAX;
                c.max_frame_height = 2;
            },
            ConfigError::FramePixelCountOverflow,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| {
                c.max_frame_width = i64::MAX as u64 + 1;
                c.max_frame_height = 1;
            },
            ConfigError::FramePixelCountExceedsI64,
        );
        assert_invalid(
            AppConfig::fixed(),
            |c| {
                c.max_frame_width = i64::MAX as u64;
                c.max_frame_height = 1;
            },
            ConfigError::PixelIntensitySumOverflow,
        );
    }

    #[test]
    fn rgb_length_overflow_is_checked_directly() {
        // The earlier production 255 × pixels bound makes this state unreachable through
        // AppConfig::validate, so exercise the shared arithmetic helper directly.
        assert_eq!(
            checked_rgb_byte_length(u64::MAX, u64::MAX),
            Err(ConfigError::RgbByteLengthOverflow)
        );
    }

    #[test]
    fn platform_index_bound_is_checked_directly() {
        // PlatformMemoryIndexOverflow is target-width dependent. An explicit narrower bound
        // verifies the production check deterministically on this host.
        assert_eq!(
            checked_rgb_byte_length(100, 299),
            Err(ConfigError::PlatformMemoryIndexOverflow)
        );
        assert_eq!(checked_rgb_byte_length(100, 300), Ok(300));
    }
}
