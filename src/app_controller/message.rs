//! Foreground commands and their reliable one-shot response values.

use std::path::PathBuf;

use crate::{
    domain::id::{ModeSessionId, SchemeId},
    inspection::message::InspectionMetadata,
    scheme::{ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DraftMutation},
};

use super::state::AppMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppCommandKind {
    EnterEditMode,
    EnterProductionMode,
    ModifyDraft,
    ValidateDraft,
    SaveDraft,
    StartTestInspection,
    StartProductionInspection,
    ReturnHome,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppCommand {
    EnterEditMode(PathBuf),
    EnterProductionMode(PathBuf),
    ModifyDraft {
        expected_draft_version: u64,
        mutation: DraftMutation,
    },
    ValidateDraft,
    SaveDraft,
    StartTestInspection,
    StartProductionInspection,
    ReturnHome,
    Shutdown,
}

impl AppCommand {
    #[must_use]
    pub const fn kind(&self) -> AppCommandKind {
        match self {
            Self::EnterEditMode(_) => AppCommandKind::EnterEditMode,
            Self::EnterProductionMode(_) => AppCommandKind::EnterProductionMode,
            Self::ModifyDraft { .. } => AppCommandKind::ModifyDraft,
            Self::ValidateDraft => AppCommandKind::ValidateDraft,
            Self::SaveDraft => AppCommandKind::SaveDraft,
            Self::StartTestInspection => AppCommandKind::StartTestInspection,
            Self::StartProductionInspection => AppCommandKind::StartProductionInspection,
            Self::ReturnHome => AppCommandKind::ReturnHome,
            Self::Shutdown => AppCommandKind::Shutdown,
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
pub enum EnterEditModeResponse {
    EnteredEditMode(ModeSessionId),
    ShuttingDown,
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
pub enum EnterProductionModeResponse {
    EnteredProductionMode(ModeSessionId),
    ShuttingDown,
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
pub enum ModifyDraftResponse {
    DraftModified(u64),
    ShuttingDown,
    InvalidMode(InvalidMode),
    DraftVersionConflict {
        expected: u64,
        actual: u64,
    },
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidateDraftResponse {
    DraftValid,
    ShuttingDown,
    InvalidMode(InvalidMode),
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveDraftResponse {
    DraftSaved {
        scheme_id: SchemeId,
        revision: u64,
        draft_version: u64,
    },
    ShuttingDown,
    InvalidMode(InvalidMode),
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
    ConfigSaveFailed {
        config_path: PathBuf,
        phase: ConfigSavePhase,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartTestInspectionResponse {
    InspectionAccepted(InspectionMetadata),
    ShuttingDown,
    InvalidMode(InvalidMode),
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
    NoFrame,
    Busy(InspectionMetadata),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartProductionInspectionResponse {
    InspectionAccepted(InspectionMetadata),
    ShuttingDown,
    InvalidMode(InvalidMode),
    NoFrame,
    Busy(InspectionMetadata),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReturnHomeResponse {
    ReturnedHome,
    ShuttingDown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShutdownCompleted;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_set_includes_shutdown_without_a_foreground_operation() {
        let command = AppCommand::ModifyDraft {
            expected_draft_version: 7,
            mutation: DraftMutation::SetName("new".into()),
        };
        assert_eq!(command.kind(), AppCommandKind::ModifyDraft);
        assert_eq!(
            AppCommand::EnterEditMode("scheme.json".into()).kind(),
            AppCommandKind::EnterEditMode
        );
        assert_eq!(
            AppCommand::ValidateDraft.kind(),
            AppCommandKind::ValidateDraft
        );
        assert_eq!(AppCommand::SaveDraft.kind(), AppCommandKind::SaveDraft);
        assert_eq!(
            AppCommand::StartTestInspection.kind(),
            AppCommandKind::StartTestInspection
        );
        assert_eq!(AppCommand::Shutdown.kind(), AppCommandKind::Shutdown);
        assert_eq!(ShutdownCompleted, ShutdownCompleted);
    }

    #[test]
    fn every_foreground_command_response_has_a_shutting_down_exit() {
        assert_eq!(
            EnterEditModeResponse::ShuttingDown,
            EnterEditModeResponse::ShuttingDown
        );
        assert_eq!(
            EnterProductionModeResponse::ShuttingDown,
            EnterProductionModeResponse::ShuttingDown
        );
        assert_eq!(
            ModifyDraftResponse::ShuttingDown,
            ModifyDraftResponse::ShuttingDown
        );
        assert_eq!(
            ValidateDraftResponse::ShuttingDown,
            ValidateDraftResponse::ShuttingDown
        );
        assert_eq!(
            SaveDraftResponse::ShuttingDown,
            SaveDraftResponse::ShuttingDown
        );
        assert_eq!(
            StartTestInspectionResponse::ShuttingDown,
            StartTestInspectionResponse::ShuttingDown
        );
        assert_eq!(
            StartProductionInspectionResponse::ShuttingDown,
            StartProductionInspectionResponse::ShuttingDown
        );
        assert_eq!(
            ReturnHomeResponse::ShuttingDown,
            ReturnHomeResponse::ShuttingDown
        );
    }

    #[test]
    fn version_conflict_and_save_phases_are_structured() {
        assert_eq!(
            ModifyDraftResponse::DraftVersionConflict {
                expected: 1,
                actual: 2
            },
            ModifyDraftResponse::DraftVersionConflict {
                expected: 1,
                actual: 2
            }
        );
        let response = SaveDraftResponse::ConfigSaveFailed {
            config_path: "scheme.json".into(),
            phase: ConfigSavePhase::ReplaceOriginal,
            diagnostic: "denied".into(),
        };
        assert!(matches!(
            response,
            SaveDraftResponse::ConfigSaveFailed {
                phase: ConfigSavePhase::ReplaceOriginal,
                ..
            }
        ));
    }
}
