//! Stable application DTOs and service ports for operator authoring.

use std::sync::Arc;

use crate::{
    domain::{
        frame::Frame,
        id::{ChannelId, FrameId, ModeSessionId, OperatorId, StageId},
    },
    scheme::NormalizedRoi,
};

/// Correlates an authoring result with the exact application state that produced it.
#[derive(Clone)]
pub struct AuthoringToken {
    generation: u64,
    payload: Option<Arc<super::editing::StoredCandidate>>,
    mode_session_id: ModeSessionId,
    source_draft_version: u64,
    channel_id: ChannelId,
    source_frame_id: FrameId,
    operator_id: OperatorId,
    optional_source_stage_id: Option<StageId>,
}

impl PartialEq for AuthoringToken {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}
impl Eq for AuthoringToken {}
impl std::fmt::Debug for AuthoringToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthoringToken")
            .field("generation", &self.generation)
            .field("session", &self.mode_session_id)
            .field("draft_version", &self.source_draft_version)
            .field("channel_id", &self.channel_id)
            .field("frame_id", &self.source_frame_id)
            .field("operator_id", &self.operator_id)
            .field("stage_id", &self.optional_source_stage_id)
            .finish()
    }
}
impl AuthoringToken {
    #[doc(hidden)]
    pub fn weak_payload(&self) -> std::sync::Weak<super::editing::StoredCandidate> {
        self.payload
            .as_ref()
            .map(Arc::downgrade)
            .unwrap_or_default()
    }
    #[must_use]
    pub fn mode_session_id(&self) -> ModeSessionId {
        self.mode_session_id
    }
    #[must_use]
    pub const fn draft_version(&self) -> u64 {
        self.source_draft_version
    }
    #[must_use]
    pub fn channel_id(&self) -> &ChannelId {
        &self.channel_id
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

    #[doc(hidden)]
    pub fn new(
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
        channel_id: ChannelId,
        source_frame_id: FrameId,
        operator_id: OperatorId,
        optional_source_stage_id: Option<StageId>,
    ) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let generation = NEXT
            .try_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |value| value.checked_add(1),
            )
            .expect("authoring token generation exhausted");
        Self {
            generation,
            payload: None,
            mode_session_id,
            source_draft_version,
            channel_id,
            source_frame_id,
            operator_id,
            optional_source_stage_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ColorExtractionSource {
    NewStage {
        channel_id: ChannelId,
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
    #[doc(hidden)]
    pub source_frame: Arc<Frame>,
}
impl ColorTargetCandidate {
    #[must_use]
    pub fn channel_id(&self) -> &ChannelId {
        self.token.channel_id()
    }
    fn pin_payload(&mut self) {
        let mut canonical = self.clone();
        canonical.token.payload = None;
        self.token.payload = Some(Arc::new(super::editing::StoredCandidate::Color(canonical)));
    }
    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
    pub fn new(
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
        let mut candidate = Self {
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
        };
        candidate.pin_payload();
        candidate
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
    #[doc(hidden)]
    pub fn source_frame(&self) -> &Arc<Frame> {
        &self.source_frame
    }
    #[doc(hidden)]
    pub fn stage_id(&self) -> &StageId {
        self.token
            .stage_id()
            .expect("color candidate has stage identity")
    }
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_test_context(
        mut self,
        session: ModeSessionId,
        version: u64,
        stage: StageId,
    ) -> Self {
        self.token = AuthoringToken::new(
            session,
            version,
            self.token.channel_id().clone(),
            self.token.frame_id(),
            self.token.operator_id().clone(),
            Some(stage),
        );
        self.pin_payload();
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorExtractionFailure {
    InvalidRoiEdge,
    RoiEdgeOutOfBounds,
    EmptyRasterizedRoi,
    ArithmeticOverflow,
    CoordinateOutOfBounds,
    PixelCountExceedsI64,
    NonFiniteResult,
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
        channel_id: ChannelId,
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
    #[doc(hidden)]
    pub source_frame: Arc<Frame>,
    #[doc(hidden)]
    pub template: crate::shape::template::ShapeTemplate,
}
impl ShapeTemplateCandidate {
    #[must_use]
    pub fn channel_id(&self) -> &ChannelId {
        self.token.channel_id()
    }
    fn pin_payload(&mut self) {
        let mut canonical = self.clone();
        canonical.token.payload = None;
        self.token.payload = Some(Arc::new(super::editing::StoredCandidate::Shape(canonical)));
    }
    #[doc(hidden)]
    pub fn new(
        token: AuthoringToken,
        search_roi: NormalizedRoi,
        preprocessing: ShapePreprocessing,
        preview: ShapeCandidatePreview,
        source_frame: Arc<Frame>,
        template: crate::shape::template::ShapeTemplate,
    ) -> Self {
        let mut candidate = Self {
            token,
            search_roi,
            preprocessing,
            preview,
            source_frame,
            template,
        };
        candidate.pin_payload();
        candidate
    }
    #[must_use]
    pub fn token(&self) -> &AuthoringToken {
        &self.token
    }
    #[doc(hidden)]
    pub fn source_frame(&self) -> &Arc<Frame> {
        &self.source_frame
    }
    #[doc(hidden)]
    pub fn template(&self) -> &crate::shape::template::ShapeTemplate {
        &self.template
    }
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_test_context(mut self, session: ModeSessionId, version: u64) -> Self {
        self.token = AuthoringToken::new(
            session,
            version,
            self.token.channel_id().clone(),
            self.token.frame_id(),
            self.token.operator_id().clone(),
            self.token.stage_id().cloned(),
        );
        self.pin_payload();
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShapeExtractionFailure {
    InvalidThresholds,
    InvalidRoiEdge,
    RoiEdgeOutOfBounds,
    EmptyRasterizedRoi,
    DimensionsExceeded,
    ArithmeticOverflow,
    CoordinateOutOfBounds,
    NoEdges,
    TooFewEdges,
    TooManyEdges,
    TemplateInvalidWidth,
    TemplateInvalidHeight,
    TemplatePixelCountExceeded,
    TemplateTooFewEdgePoints,
    TemplateTooManyEdgePoints,
    TemplatePointOutOfBounds,
    TemplatePointsNotStrictlyOrdered,
    TemplateIntegrityMismatch,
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
#[doc(hidden)]
pub struct AuthoringContext {
    pub channel_id: ChannelId,
    pub mode_session_id: ModeSessionId,
    pub draft_version: u64,
    pub frame: Arc<Frame>,
}

#[derive(Clone)]
#[doc(hidden)]
pub struct PreparedColorAuthoring {
    pub stage_id: StageId,
    pub existing_stage_id: Option<StageId>,
    pub expected_operator_id: OperatorId,
    pub roi: NormalizedRoi,
}

#[derive(Clone)]
#[doc(hidden)]
pub struct PreparedShapeAuthoring {
    pub source_stage_id: Option<StageId>,
    pub expected_operator_id: OperatorId,
    pub roi: NormalizedRoi,
    pub preprocessing: ShapePreprocessing,
}

#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub enum AuthoringPreparationFailure {
    OperatorMismatch {
        stage_id: StageId,
        actual_operator_id: OperatorId,
    },
    InvalidRoi,
    InvalidThresholds,
}

/// Synchronous, blocking authoring compute port. Drivers choose the executor.
#[doc(hidden)]
pub trait AuthoringService: Send + Sync {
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
        let token = AuthoringToken::new(
            session,
            7,
            ChannelId::new("main").unwrap(),
            frame,
            operator.clone(),
            Some(stage.clone()),
        );

        assert_eq!(token.mode_session_id(), session);
        assert_eq!(token.draft_version(), 7);
        assert_eq!(token.channel_id().as_str(), "main");
        assert_eq!(token.frame_id(), frame);
        assert_eq!(token.operator_id(), &operator);
        assert_eq!(token.stage_id(), Some(&stage));
    }
}
