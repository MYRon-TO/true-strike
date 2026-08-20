//! Stage-6 foreground commands and their reliable one-shot response values.

use std::path::PathBuf;

use crate::{
    domain::id::ModeSessionId,
    inspection::message::InspectionMetadata,
    scheme::{ConfigLoadPhase, ConfigLocation},
};

use super::state::AppMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppCommandKind {
    EnterProductionMode,
    StartProductionInspection,
    ReturnHome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppCommand {
    EnterProductionMode(PathBuf),
    StartProductionInspection,
    ReturnHome,
}

impl AppCommand {
    #[must_use]
    pub const fn kind(&self) -> AppCommandKind {
        match self {
            Self::EnterProductionMode(_) => AppCommandKind::EnterProductionMode,
            Self::StartProductionInspection => AppCommandKind::StartProductionInspection,
            Self::ReturnHome => AppCommandKind::ReturnHome,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidMode {
    pub command: AppCommandKind,
    pub actual: AppMode,
    pub expected: AppMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnterProductionModeResponse {
    EnteredProductionMode(ModeSessionId),
    InvalidMode(InvalidMode),
    ConfigLoadFailed {
        config_path: PathBuf,
        phase: ConfigLoadPhase,
        diagnostic: String,
    },
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartProductionInspectionResponse {
    InspectionAccepted(InspectionMetadata),
    InvalidMode(InvalidMode),
    NoFrame,
    Busy(InspectionMetadata),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReturnHomeResponse {
    ReturnedHome,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    };
    use crate::inspection::message::InspectionKind;

    fn metadata() -> InspectionMetadata {
        InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Production,
            FrameIdGenerator::new().next(),
            SchemeId::new("scheme").unwrap(),
            2,
            UtcTimestamp::new(1, 0).unwrap(),
        )
    }

    #[test]
    fn invalid_mode_keeps_command_actual_and_expected_modes() {
        let rejection = InvalidMode {
            command: AppCommandKind::StartProductionInspection,
            actual: AppMode::Home,
            expected: AppMode::ProductionMode,
        };
        assert_eq!(
            StartProductionInspectionResponse::InvalidMode(rejection).clone(),
            StartProductionInspectionResponse::InvalidMode(rejection)
        );
    }

    #[test]
    fn no_frame_and_busy_are_stably_distinct() {
        assert_ne!(
            StartProductionInspectionResponse::NoFrame,
            StartProductionInspectionResponse::Busy(metadata())
        );
    }

    #[test]
    fn command_set_contains_only_stage_six_foreground_commands() {
        assert_eq!(
            AppCommand::EnterProductionMode(PathBuf::from("scheme.json")).kind(),
            AppCommandKind::EnterProductionMode
        );
        assert_eq!(
            AppCommand::StartProductionInspection.kind(),
            AppCommandKind::StartProductionInspection
        );
        assert_eq!(AppCommand::ReturnHome.kind(), AppCommandKind::ReturnHome);
    }
}
