//! Foreground commands and their reliable one-shot response values.

use std::{path::PathBuf, sync::Arc};

use crate::{
    camera::adapter::{CameraDeviceSummary, CameraEnumerationError, CameraOpenError},
    domain::{
        frame::Frame,
        id::{FrameId, ModeSessionId, OperatorId, SchemeId, StageId},
    },
    inspection::message::InspectionMetadata,
    scheme::{
        ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DraftMutation, NormalizedRoi,
        operators::color_measurement::ColorMeasurementError,
    },
    shape::{preprocess::ShapeTemplateBounds, template::ShapeTemplate},
};

use super::state::AppMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppCommandKind {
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
    EnumerateCameraDevices,
    EnterEditMode {
        config_path: PathBuf,
        camera_device_id: String,
    },
    EnterProductionMode {
        config_path: PathBuf,
        camera_device_id: String,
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
    StartTestInspection,
    StartProductionInspection,
    ReturnHome,
    Shutdown,
}

impl AppCommand {
    #[must_use]
    pub const fn kind(&self) -> AppCommandKind {
        match self {
            Self::EnumerateCameraDevices => AppCommandKind::EnumerateCameraDevices,
            Self::EnterEditMode { .. } => AppCommandKind::EnterEditMode,
            Self::EnterProductionMode { .. } => AppCommandKind::EnterProductionMode,
            Self::ModifyDraft { .. } => AppCommandKind::ModifyDraft,
            Self::ValidateDraft => AppCommandKind::ValidateDraft,
            Self::SaveDraft => AppCommandKind::SaveDraft,
            Self::ExtractColorTarget { .. } => AppCommandKind::ExtractColorTarget,
            Self::ExtractShapeTemplate { .. } => AppCommandKind::ExtractShapeTemplate,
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
pub enum EnumerateCameraDevicesResponse {
    Devices(Vec<CameraDeviceSummary>),
    ShuttingDown,
    InvalidMode(InvalidMode),
    EnumerationFailed(CameraEnumerationError),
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
    CameraOpenFailed(CameraOpenError),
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
    CameraOpenFailed(CameraOpenError),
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
pub enum ColorExtractionSource {
    NewStage {
        stage_id: StageId,
        roi: NormalizedRoi,
    },
    ExistingStage {
        stage_id: StageId,
    },
}

impl ColorExtractionSource {
    #[must_use]
    pub fn stage_id(&self) -> &StageId {
        match self {
            Self::NewStage { stage_id, .. } | Self::ExistingStage { stage_id } => stage_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorTargetCandidate {
    pub mode_session_id: ModeSessionId,
    pub source_draft_version: u64,
    pub source_frame_id: FrameId,
    pub source_frame: Arc<Frame>,
    pub stage_id: StageId,
    pub source_roi: NormalizedRoi,
    pub mean_r: f64,
    pub mean_g: f64,
    pub mean_b: f64,
    pub target_h_deg: f64,
    pub target_s: f64,
    pub target_v: f64,
    pub pixel_count: i64,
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
    ExtractionFailed(ColorMeasurementError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShapePreprocessing {
    pub low_threshold: u16,
    pub high_threshold: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeExtractionSource {
    NewStage {
        search_roi: NormalizedRoi,
        preprocessing: ShapePreprocessing,
    },
    ExistingStage {
        stage_id: StageId,
        search_roi: NormalizedRoi,
        preprocessing: ShapePreprocessing,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeTemplateCandidate {
    pub mode_session_id: ModeSessionId,
    pub source_draft_version: u64,
    pub source_frame_id: FrameId,
    pub source_frame: Arc<Frame>,
    pub optional_source_stage_id: Option<StageId>,
    pub search_roi: NormalizedRoi,
    pub preprocessing: ShapePreprocessing,
    pub template: ShapeTemplate,
    pub template_bounds: ShapeTemplateBounds,
    pub edge_count: usize,
    pub edge_density: f64,
    pub raw_edge_count: usize,
    pub border_filtered_edge_count: usize,
    pub border_filtered_edge_ratio: f64,
}

#[derive(Clone, Debug, PartialEq)]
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
            AppCommand::EnterEditMode {
                config_path: "scheme.json".into(),
                camera_device_id: "camera-0".into(),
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
