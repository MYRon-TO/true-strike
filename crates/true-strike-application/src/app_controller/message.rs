//! Foreground commands and their reliable one-shot response values.

use std::path::PathBuf;

pub use crate::application::authoring::{
    ColorExtractionFailure, ColorExtractionSource, ColorTargetCandidate, ShapeExtractionSource,
    ShapePreprocessing, ShapeTemplateCandidate,
};
use crate::{
    camera::adapter::{CameraDeviceSummary, CameraEnumerationError, CameraOpenError},
    domain::id::{ModeSessionId, OperatorId, SchemeId, StageId},
    inspection::message::InspectionMetadata,
    scheme::{ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DraftMutation},
};

use super::{
    binding::{BindingInvalid, CameraBinding},
    state::AppMode,
};
use crate::domain::id::ChannelId;
pub use crate::domain::id::{CaptureId, PairingId};
pub use crate::inspection::message::InspectionScope;
pub use crate::scheme::manager::ChannelSummary;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppCommandKind {
    BeginPairing,
    StartDevicePreview,
    StopDevicePreview,
    CancelPairing,
    ListSchemeChannels,
    OpenEditChannels,
    EnumerateCameraDevices,
    EnterEditMode,
    EnterProductionMode,
    ModifyDraft,
    ValidateDraft,
    SaveDraft,
    StartTestInspection,
    ExtractColorTarget,
    ExtractShapeTemplate,
    StartProductionInspection,
    ReturnHome,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppCommand {
    BeginPairing(PairingSource),
    StartDevicePreview {
        pairing_id: PairingId,
        device_id: String,
    },
    StopDevicePreview {
        pairing_id: PairingId,
        device_id: String,
    },
    CancelPairing(PairingId),
    EditDraft {
        expected_draft_version: u64,
        request: crate::application::editing::EditRequest,
    },
    ConfirmColorForInsert(crate::application::authoring::ConfirmAuthoring),
    CancelAuthoring(crate::application::authoring::CancelAuthoring),
    ListSchemeChannels {
        config_path: PathBuf,
    },
    OpenEditChannels {
        bindings: Vec<CameraBinding>,
    },
    EnumerateCameraDevices,
    EnterEditMode {
        config_path: PathBuf,
    },
    EnterProductionMode {
        config_path: PathBuf,
        bindings: Vec<CameraBinding>,
    },
    ModifyDraft {
        expected_draft_version: u64,
        mutation: DraftMutation,
    },
    ValidateDraft,
    SaveDraft,
    ExtractColorTarget {
        expected_draft_version: u64,
        source: ColorExtractionSource,
    },
    ExtractShapeTemplate {
        expected_draft_version: u64,
        source: ShapeExtractionSource,
    },
    StartTestInspection(InspectionScope),
    StartProductionInspection,
    ReturnHome,
    Shutdown,
}

impl AppCommand {
    #[must_use]
    pub const fn kind(&self) -> AppCommandKind {
        match self {
            Self::BeginPairing(_) => AppCommandKind::BeginPairing,
            Self::StartDevicePreview { .. } => AppCommandKind::StartDevicePreview,
            Self::StopDevicePreview { .. } => AppCommandKind::StopDevicePreview,
            Self::CancelPairing(_) => AppCommandKind::CancelPairing,
            Self::EditDraft { .. } | Self::CancelAuthoring(_) => AppCommandKind::ModifyDraft,
            Self::ConfirmColorForInsert(_) => AppCommandKind::ExtractColorTarget,
            Self::ListSchemeChannels { .. } => AppCommandKind::ListSchemeChannels,
            Self::OpenEditChannels { .. } => AppCommandKind::OpenEditChannels,
            Self::EnumerateCameraDevices => AppCommandKind::EnumerateCameraDevices,
            Self::EnterEditMode { .. } => AppCommandKind::EnterEditMode,
            Self::EnterProductionMode { .. } => AppCommandKind::EnterProductionMode,
            Self::ModifyDraft { .. } => AppCommandKind::ModifyDraft,
            Self::ValidateDraft => AppCommandKind::ValidateDraft,
            Self::SaveDraft => AppCommandKind::SaveDraft,
            Self::ExtractColorTarget { .. } => AppCommandKind::ExtractColorTarget,
            Self::ExtractShapeTemplate { .. } => AppCommandKind::ExtractShapeTemplate,
            Self::StartTestInspection(_) => AppCommandKind::StartTestInspection,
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
    pub expected: &'static [AppMode],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PairingSource {
    Production(PathBuf),
    Edit(ModeSessionId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairingInvalid {
    AlreadyActive,
    SourceMismatch,
    StalePairing,
    UnknownDevice,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BeginPairingResponse {
    PairingStarted {
        pairing_id: PairingId,
        devices: Vec<CameraDeviceSummary>,
    },
    ShuttingDown,
    InvalidMode(InvalidMode),
    PairingInvalid(PairingInvalid),
    EnumerationFailed(CameraEnumerationError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartDevicePreviewResponse {
    PreviewStarted(CaptureId),
    ShuttingDown,
    InvalidMode(InvalidMode),
    PairingInvalid(PairingInvalid),
    PreviewUnavailable {
        device_id: String,
        reason: CameraUnavailableReason,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StopDevicePreviewResponse {
    PreviewStopped,
    ShuttingDown,
    InvalidMode(InvalidMode),
    PairingInvalid(PairingInvalid),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CancelPairingResponse {
    PairingCancelled,
    ShuttingDown,
    InvalidMode(InvalidMode),
    PairingInvalid(PairingInvalid),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnumerateCameraDevicesResponse {
    Devices(Vec<CameraDeviceSummary>),
    ShuttingDown,
    InvalidMode(InvalidMode),
    EnumerationFailed(CameraEnumerationError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CameraUnavailable {
    pub channel_id: ChannelId,
    pub reason: CameraUnavailableReason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraUnavailableReason {
    NotOpened,
    CaptureInterrupted,
    OpenFailed(CameraOpenError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OpenEditChannelsResponse {
    PairingInvalid(PairingInvalid),
    ChannelsOpened(Vec<ChannelId>),
    ShuttingDown,
    InvalidMode(InvalidMode),
    BindingInvalid(BindingInvalid),
    CameraUnavailable(CameraUnavailable),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ListSchemeChannelsResponse {
    SchemeChannels(Vec<ChannelSummary>),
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
pub enum EnterEditModeResponse {
    PairingInvalid(PairingInvalid),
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
    PairingInvalid(PairingInvalid),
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
    BindingInvalid(BindingInvalid),
    CameraUnavailable(CameraUnavailable),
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

#[derive(Clone, Debug, PartialEq)]
pub enum ExtractColorTargetResponse {
    Candidate(ColorTargetCandidate),
    ShuttingDown,
    InvalidMode(InvalidMode),
    DraftVersionConflict {
        expected: u64,
        actual: u64,
    },
    StageNotFound(StageId),
    OperatorMismatch {
        stage_id: StageId,
        actual_operator_id: OperatorId,
    },
    NoFrame,
    ExtractionFailed(ColorExtractionFailure),
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum ExtractShapeTemplateResponse {
    Candidate(ShapeTemplateCandidate),
    ShuttingDown,
    InvalidMode(InvalidMode),
    DraftVersionConflict {
        expected: u64,
        actual: u64,
    },
    StageNotFound(StageId),
    OperatorMismatch {
        stage_id: StageId,
        actual_operator_id: OperatorId,
    },
    InvalidRoi,
    InvalidThresholds,
    NoFrame,
    NoEdges,
    TooFewEdges,
    TooManyEdges,
    ResourceLimitExceeded,
    ExtractionFailed,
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
    CameraUnavailable(CameraUnavailable),
    NoFrame(ChannelId),
    Busy(InspectionMetadata),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartProductionInspectionResponse {
    InspectionAccepted(InspectionMetadata),
    ShuttingDown,
    InvalidMode(InvalidMode),
    CameraUnavailable(CameraUnavailable),
    NoFrame(ChannelId),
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
    use crate::{domain::id::StageId, scheme::NormalizedRoi};

    #[test]
    fn command_set_includes_shutdown_without_a_foreground_operation() {
        let command = AppCommand::ModifyDraft {
            expected_draft_version: 7,
            mutation: DraftMutation::SetName("new".into()),
        };
        assert_eq!(command.kind(), AppCommandKind::ModifyDraft);
        assert_eq!(
            AppCommand::EnterEditMode {
                config_path: "scheme.json".into(),
            }
            .kind(),
            AppCommandKind::EnterEditMode
        );
        assert_eq!(
            AppCommand::ValidateDraft.kind(),
            AppCommandKind::ValidateDraft
        );
        assert_eq!(AppCommand::SaveDraft.kind(), AppCommandKind::SaveDraft);
        assert_eq!(
            AppCommand::ExtractColorTarget {
                expected_draft_version: 3,
                source: ColorExtractionSource::ExistingStage {
                    stage_id: StageId::new("color").unwrap(),
                },
            }
            .kind(),
            AppCommandKind::ExtractColorTarget
        );
        assert_eq!(
            AppCommand::ExtractShapeTemplate {
                expected_draft_version: 3,
                source: ShapeExtractionSource::NewStage {
                    channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
                    search_roi: NormalizedRoi {
                        x: 0.1,
                        y: 0.1,
                        width: 0.8,
                        height: 0.8
                    },
                    preprocessing: ShapePreprocessing {
                        low_threshold: 112,
                        high_threshold: 224
                    },
                },
            }
            .kind(),
            AppCommandKind::ExtractShapeTemplate
        );
        assert_eq!(
            AppCommand::StartTestInspection(InspectionScope::Workpiece).kind(),
            AppCommandKind::StartTestInspection
        );
        assert_eq!(AppCommand::Shutdown.kind(), AppCommandKind::Shutdown);
        assert_eq!(ShutdownCompleted, ShutdownCompleted);
    }

    #[test]
    fn compatibility_commands_keep_their_stable_operation_kinds() {
        use crate::domain::id::{FrameIdGenerator, ModeSessionIdGenerator};

        let token = crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            1,
            crate::domain::id::ChannelId::new("main").unwrap(),
            FrameIdGenerator::new().next(),
            OperatorId::new("operator").unwrap(),
            None,
        );
        assert_eq!(
            AppCommand::EditDraft {
                expected_draft_version: 1,
                request: crate::application::editing::EditRequest::SetName("name".into()),
            }
            .kind(),
            AppCommandKind::ModifyDraft
        );
        assert_eq!(
            AppCommand::CancelAuthoring(crate::application::authoring::CancelAuthoring::new(
                token.clone(),
            ))
            .kind(),
            AppCommandKind::ModifyDraft
        );
        assert_eq!(
            AppCommand::ConfirmColorForInsert(
                crate::application::authoring::ConfirmAuthoring::new(token),
            )
            .kind(),
            AppCommandKind::ExtractColorTarget
        );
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
            ExtractColorTargetResponse::ShuttingDown,
            ExtractColorTargetResponse::ShuttingDown
        );
        assert_eq!(
            ExtractShapeTemplateResponse::ShuttingDown,
            ExtractShapeTemplateResponse::ShuttingDown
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
