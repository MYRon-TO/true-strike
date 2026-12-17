//! Application editing requests and read-only specialized editor values.

use super::authoring::{AuthoringToken, ColorTargetCandidate, ShapeTemplateCandidate};
use crate::{
    domain::{
        geometry::NormalizedRoi,
        id::{ChannelId, OperatorId, StageId},
    },
    scheme::{DecisionRule, DraftMutation, InspectionSchemeConfig, StageConfig},
};
pub const ACHROMATIC_S_THRESHOLD: f64 = 0.10;
pub const BLACK_V_THRESHOLD: f64 = 0.08;
pub use crate::scheme::{OperatorEditorCatalog, OperatorEditorEntry};
pub use crate::scheme_config::{OperatorAuthoringCapability, OperatorEditorCapability};

/// Input bounds and initial values of the application shape editor.
pub const MAX_TRANSLATION_PX: u8 = 16;
pub const MAX_ROTATION_DEG: f64 = 8.0;
pub const MAX_MATCH_DISTANCE_PX: f64 = 8.0;
pub const MAX_COVERAGE_RATIO: f64 = 1.0;
pub const MAX_GRADIENT_THRESHOLD: u16 = 2040;
pub const RECOMMENDED_LOW_THRESHOLD: u16 = 112;
pub const RECOMMENDED_HIGH_THRESHOLD: u16 = 224;
pub const RECOMMENDED_MAXIMUM_TRANSLATION_X_PX: i64 = 15;
pub const RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX: i64 = 15;
pub const RECOMMENDED_MAXIMUM_ROTATION_DEG: f64 = 5.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoringConfirmationFailure {
    ShuttingDown,
    StaleCandidate,
}
pub const STALE_AUTHORING_CODE: &str = "application.authoring.stale_candidate";
pub type ConfirmColorFormResponse = Result<ColorTargetCandidate, AuthoringConfirmationFailure>;

#[derive(Clone, Debug, PartialEq)]
pub struct ColorEditorValues {
    pub roi: NormalizedRoi,
    pub target_h_deg: f64,
    pub target_s: f64,
    pub target_v: f64,
    pub tolerance_h_deg: f64,
    pub tolerance_s: f64,
    pub tolerance_v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeEditorValues {
    pub search_roi: NormalizedRoi,
    pub low_threshold: u16,
    pub high_threshold: u16,
    pub maximum_translation_x_px: u8,
    pub maximum_translation_y_px: u8,
    pub maximum_rotation_deg: f64,
    pub maximum_match_distance: f64,
    pub minimum_edge_coverage: f64,
    pub maximum_missing_ratio: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShapeTemplateSummary {
    pub canonical_width: u16,
    pub canonical_height: u16,
    pub edge_count: u32,
}

#[cfg(any(test, feature = "test-support"))]
impl ShapeTemplateSummary {
    #[doc(hidden)]
    pub fn from_template(template: &crate::shape::template::ShapeTemplate) -> Self {
        Self {
            canonical_width: template.canonical_width(),
            canonical_height: template.canonical_height(),
            edge_count: template.element_count(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditorValues {
    Color(ColorEditorValues),
    Shape(ShapeEditorValues, ShapeTemplateSummary),
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditRequest {
    SetName(String),
    InsertChannel {
        channel_id: ChannelId,
        display_name: String,
        before_channel_id: Option<ChannelId>,
    },
    RemoveChannel(ChannelId),
    MoveChannel {
        channel_id: ChannelId,
        before_channel_id: Option<ChannelId>,
    },
    SetChannelDisplayName {
        channel_id: ChannelId,
        display_name: String,
    },
    SetStageDisplayName {
        stage_id: StageId,
        display_name: String,
    },
    RemoveStage(StageId),
    SetStageEnabled {
        stage_id: StageId,
        enabled: bool,
    },
    MoveStage {
        stage_id: StageId,
        before_stage_id: Option<StageId>,
    },
    SetDecisionRule(DecisionRule),
    UpdateColor {
        stage_id: StageId,
        values: ColorEditorValues,
    },
    InsertColor {
        channel_id: ChannelId,
        operator_id: OperatorId,
        stage_id: StageId,
        display_name: String,
        before_stage_id: Option<StageId>,
        values: ColorEditorValues,
    },
    UpdateShape {
        stage_id: StageId,
        values: ShapeEditorValues,
    },
    ConfirmColor {
        channel_id: ChannelId,
        token: AuthoringToken,
    },
    ConfirmShape {
        channel_id: ChannelId,
        token: AuthoringToken,
        stage_id: StageId,
        display_name: String,
        values: ShapeEditorValues,
    },
}

/// Kept by the application, never supplied by a confirmation request.
#[derive(Clone, Debug)]
#[doc(hidden)]
pub enum StoredCandidate {
    Color(ColorTargetCandidate),
    Shape(ShapeTemplateCandidate),
}
impl StoredCandidate {
    pub(crate) fn token(&self) -> &AuthoringToken {
        match self {
            Self::Color(value) => value.token(),
            Self::Shape(value) => value.token(),
        }
    }
}

/// One registered confirmation authority; the returned token owns its resource lease.
#[derive(Default)]
pub(crate) struct CandidateStore {
    payload: std::sync::Weak<StoredCandidate>,
    pub(crate) new_color: bool,
}
impl CandidateStore {
    pub(crate) fn register(&mut self, token: &AuthoringToken, new_color: bool) {
        self.new_color = new_color;
        self.payload = token.weak_payload();
    }
    pub(crate) fn current(&self) -> Option<std::sync::Arc<StoredCandidate>> {
        self.payload.upgrade()
    }
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn cancel(&mut self, token: &AuthoringToken) -> bool {
        let matches = self
            .current()
            .is_some_and(|candidate| candidate.token() == token);
        if matches {
            self.clear();
        }
        matches
    }
}

/// Encoding and concrete parameter parsing are implemented by injected adapters.
pub trait OperatorEditingAdapter: Send + Sync {
    fn project(&self, stage: &StageConfig) -> EditorValues;
    fn mutation(
        &self,
        config: &InspectionSchemeConfig,
        request: &EditRequest,
        candidate: Option<&AuthoringCandidate>,
    ) -> Result<DraftMutation, &'static str>;
}

/// Read-only adapter input; applications retain the candidate payload.
pub enum AuthoringCandidate {
    Color(ColorTargetCandidate),
    Shape(ShapeTemplateCandidate),
}

impl From<&StoredCandidate> for AuthoringCandidate {
    fn from(candidate: &StoredCandidate) -> Self {
        match candidate {
            StoredCandidate::Color(value) => Self::Color(value.clone()),
            StoredCandidate::Shape(value) => Self::Shape(value.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator},
        time::UtcTimestamp,
    };
    use std::sync::Arc;

    fn candidate() -> ColorTargetCandidate {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ));
        ColorTargetCandidate::new(
            AuthoringToken::new(
                ModeSessionIdGenerator::new().next(),
                4,
                crate::domain::id::ChannelId::new("main").unwrap(),
                frame.frame_id(),
                OperatorId::new("operator").unwrap(),
                Some(StageId::new("stage").unwrap()),
            ),
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            frame,
            1.0,
            2.0,
            3.0,
            120.0,
            0.5,
            0.5,
            1,
        )
    }

    #[test]
    fn token_lease_keeps_resources_but_registration_does_not() {
        let candidate = candidate();
        let frame = Arc::downgrade(candidate.source_frame());
        let mut store = CandidateStore::default();
        store.register(candidate.token(), false);
        let token = candidate.token().clone();
        drop(candidate);
        assert!(frame.upgrade().is_some());
        assert!(store.current().is_some());
        drop(token);
        assert!(frame.upgrade().is_none());
        assert!(store.current().is_none());
    }

    #[test]
    fn confirmation_payload_is_not_the_mutable_preview_copy() {
        let mut candidate = candidate();
        let mut store = CandidateStore::default();
        store.register(candidate.token(), false);
        candidate.target_h_deg = 240.0;
        candidate.source_roi.width = 0.5;
        let payload = store.current().unwrap();
        let StoredCandidate::Color(frozen) = &*payload else {
            panic!();
        };
        assert_eq!(frozen.target_h_deg, 120.0);
        assert_eq!(frozen.source_roi.width, 1.0);
        assert_eq!(frozen.token(), candidate.token());
    }

    #[test]
    fn cancellation_revokes_only_the_current_token() {
        let first = candidate();
        let second = candidate();
        let mut store = CandidateStore::default();
        store.register(first.token(), false);
        store.register(second.token(), false);
        assert!(!store.cancel(first.token()));
        assert!(store.current().is_some());
        assert!(store.cancel(second.token()));
        assert!(store.current().is_none());
        assert!(!store.cancel(second.token()));
    }
}
