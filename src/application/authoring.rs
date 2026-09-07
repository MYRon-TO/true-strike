//! Stable application DTOs and service ports for operator authoring.

use std::sync::Arc;

use crate::{
    domain::{
        frame::Frame,
        id::{FrameId, ModeSessionId, OperatorId, StageId},
    },
    scheme::NormalizedRoi,
};

/// Correlates an authoring result with the exact application state that produced it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoringToken {
    mode_session_id: ModeSessionId,
    source_draft_version: u64,
    source_frame_id: FrameId,
    operator_id: OperatorId,
    optional_source_stage_id: Option<StageId>,
}

impl AuthoringToken {
    #[must_use]
    pub fn mode_session_id(&self) -> ModeSessionId {
        self.mode_session_id
    }
    #[must_use]
    pub const fn draft_version(&self) -> u64 {
        self.source_draft_version
    }
    #[must_use]
    pub fn frame_id(&self) -> FrameId {
        self.source_frame_id
    }
    #[must_use]
    pub fn operator_id(&self) -> &OperatorId {
        &self.operator_id
    }
    #[must_use]
    pub fn stage_id(&self) -> Option<&StageId> {
        self.optional_source_stage_id.as_ref()
    }

    pub(crate) fn new(
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
        source_frame_id: FrameId,
        operator_id: OperatorId,
        optional_source_stage_id: Option<StageId>,
    ) -> Self {
        Self {
            mode_session_id,
            source_draft_version,
            source_frame_id,
            operator_id,
            optional_source_stage_id,
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPreview {
    pub mean_r: f64,
    pub mean_g: f64,
    pub mean_b: f64,
    pub target_h_deg: f64,
    pub target_s: f64,
    pub target_v: f64,
    pub pixel_count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorTargetCandidate {
    token: AuthoringToken,
    pub source_roi: NormalizedRoi,
    pub mean_r: f64,
    pub mean_g: f64,
    pub mean_b: f64,
    pub target_h_deg: f64,
    pub target_s: f64,
    pub target_v: f64,
    pub pixel_count: i64,
    pub(crate) source_frame: Arc<Frame>,
}
impl ColorTargetCandidate {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        token: AuthoringToken,
        source_roi: NormalizedRoi,
        source_frame: Arc<Frame>,
        mean_r: f64,
        mean_g: f64,
        mean_b: f64,
        target_h_deg: f64,
        target_s: f64,
        target_v: f64,
        pixel_count: i64,
    ) -> Self {
        Self {
            token,
            source_roi,
            source_frame,
            mean_r,
            mean_g,
            mean_b,
            target_h_deg,
            target_s,
            target_v,
            pixel_count,
        }
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
    pub(crate) fn source_frame(&self) -> &Arc<Frame> {
        &self.source_frame
    }
    pub(crate) fn stage_id(&self) -> &StageId {
        self.token
            .stage_id()
            .expect("color candidate has stage identity")
    }
    #[cfg(test)]
    pub(crate) fn with_test_context(
        mut self,
        session: ModeSessionId,
        version: u64,
        stage: StageId,
    ) -> Self {
        self.token = AuthoringToken::new(
            session,
            version,
            self.token.frame_id(),
            self.token.operator_id().clone(),
            Some(stage),
        );
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorExtractionFailure {
    InvalidRoi,
    EmptyRoi,
    ArithmeticOverflow,
    InvalidColor,
}

pub type ColorAuthoringResult = Result<ColorTargetCandidate, ColorExtractionFailure>;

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelPoint {
    pub x: u32,
    pub y: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelBounds {
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeCandidatePreview {
    pub canonical_width: u32,
    pub canonical_height: u32,
    pub edge_points: Vec<PixelPoint>,
    pub bounds: PixelBounds,
    pub edge_count: usize,
    pub edge_density: f64,
    pub raw_edge_count: usize,
    pub border_filtered_edge_count: usize,
    pub border_filtered_edge_ratio: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeTemplateCandidate {
    token: AuthoringToken,
    pub search_roi: NormalizedRoi,
    pub preprocessing: ShapePreprocessing,
    pub preview: ShapeCandidatePreview,
    pub(crate) source_frame: Arc<Frame>,
    pub(crate) template: crate::shape::template::ShapeTemplate,
}
impl ShapeTemplateCandidate {
    pub(crate) fn new(
        token: AuthoringToken,
        search_roi: NormalizedRoi,
        preprocessing: ShapePreprocessing,
        preview: ShapeCandidatePreview,
        source_frame: Arc<Frame>,
        template: crate::shape::template::ShapeTemplate,
    ) -> Self {
        Self {
            token,
            search_roi,
            preprocessing,
            preview,
            source_frame,
            template,
        }
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
    pub(crate) fn source_frame(&self) -> &Arc<Frame> {
        &self.source_frame
    }
    pub(crate) fn template(&self) -> &crate::shape::template::ShapeTemplate {
        &self.template
    }
    #[cfg(test)]
    pub(crate) fn with_test_context(mut self, session: ModeSessionId, version: u64) -> Self {
        self.token = AuthoringToken::new(
            session,
            version,
            self.token.frame_id(),
            self.token.operator_id().clone(),
            self.token.stage_id().cloned(),
        );
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShapeExtractionFailure {
    InvalidRoi,
    InvalidThresholds,
    NoEdges,
    TooFewEdges,
    TooManyEdges,
    ResourceLimitExceeded,
    ExtractionFailed,
}
pub type ShapeAuthoringResult = Result<ShapeTemplateCandidate, ShapeExtractionFailure>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmAuthoring {
    token: AuthoringToken,
}
impl ConfirmAuthoring {
    #[must_use]
    pub fn new(token: AuthoringToken) -> Self {
        Self { token }
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancelAuthoring {
    token: AuthoringToken,
}
impl CancelAuthoring {
    #[must_use]
    pub fn new(token: AuthoringToken) -> Self {
        Self { token }
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
}
#[derive(Clone)]
pub(crate) struct AuthoringContext {
    pub mode_session_id: ModeSessionId,
    pub draft_version: u64,
    pub frame: Arc<Frame>,
}

#[derive(Clone)]
pub(crate) struct PreparedColorAuthoring {
    pub stage_id: StageId,
    pub existing_stage_id: Option<StageId>,
    pub expected_operator_id: OperatorId,
    pub roi: NormalizedRoi,
}

#[derive(Clone)]
pub(crate) struct PreparedShapeAuthoring {
    pub source_stage_id: Option<StageId>,
    pub expected_operator_id: OperatorId,
    pub roi: NormalizedRoi,
    pub preprocessing: ShapePreprocessing,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AuthoringPreparationFailure {
    OperatorMismatch {
        stage_id: StageId,
        actual_operator_id: OperatorId,
    },
    InvalidRoi,
    InvalidThresholds,
}

/// Synchronous, blocking authoring compute port. Drivers choose the executor.
pub(crate) trait AuthoringService: Send + Sync {
    fn prepare_color(
        &self,
        config: &crate::scheme::InspectionSchemeConfig,
        source: &ColorExtractionSource,
    ) -> Result<PreparedColorAuthoring, AuthoringPreparationFailure>;

    fn extract_color(
        &self,
        context: AuthoringContext,
        prepared: PreparedColorAuthoring,
    ) -> ColorAuthoringResult;

    fn prepare_shape(
        &self,
        config: &crate::scheme::InspectionSchemeConfig,
        source: &ShapeExtractionSource,
    ) -> Result<PreparedShapeAuthoring, AuthoringPreparationFailure>;

    fn extract_shape(
        &self,
        context: AuthoringContext,
        prepared: PreparedShapeAuthoring,
    ) -> ShapeAuthoringResult;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoringFailure {
    StaleSession,
    DraftVersionConflict,
    OperatorMismatch,
    StageNotFound,
    InvalidCandidate,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::{FrameIdGenerator, ModeSessionIdGenerator};

    #[test]
    fn authoring_token_exposes_only_the_fixed_correlation_identity() {
        let session = ModeSessionIdGenerator::new().next();
        let frame = FrameIdGenerator::new().next();
        let operator = OperatorId::new("shape_template_match").unwrap();
        let stage = StageId::new("shape").unwrap();
        let token = AuthoringToken::new(session, 7, frame, operator.clone(), Some(stage.clone()));

        assert_eq!(token.mode_session_id(), session);
        assert_eq!(token.draft_version(), 7);
        assert_eq!(token.frame_id(), frame);
        assert_eq!(token.operator_id(), &operator);
        assert_eq!(token.stage_id(), Some(&stage));
    }
}
