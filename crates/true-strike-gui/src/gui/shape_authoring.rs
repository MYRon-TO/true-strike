//! Pure GUI-local lifecycle for shape-template authoring resources.

use crate::{
    app_controller::{
        message::{ShapeExtractionSource, ShapeTemplateCandidate},
        snapshot::EditScreenSnapshot,
    },
    domain::id::{ModeSessionId, StageId},
};

use super::edit::{ModifyObservation, ModifyOutcome};
use crate::app_controller::message::ModifyDraftResponse;

#[cfg(any(test, feature = "test-support"))]
pub(super) const SHAPE_TEMPLATE_MATCH_OPERATOR_ID: &str =
    crate::builtin_operators::shape_template_match::OPERATOR_ID;

#[derive(Clone, Debug)]
pub(super) enum ShapeAuthoringState {
    Idle {
        generation: u64,
    },
    SelectingNewStageRoi {
        generation: u64,
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
    },
    Extracting {
        generation: u64,
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
        source: ShapeExtractionSource,
    },
    CandidatePreview {
        generation: u64,
        source: ShapeExtractionSource,
        candidate: ShapeTemplateCandidate,
    },
    ApplyingInsert {
        generation: u64,
        candidate: ShapeTemplateCandidate,
        source: ShapeExtractionSource,
        inserted_stage_id: StageId,
        observation: ModifyObservation,
    },
    ApplyingReplacement {
        generation: u64,
        candidate: ShapeTemplateCandidate,
        stage_id: StageId,
        observation: ModifyObservation,
    },
}

impl Default for ShapeAuthoringState {
    fn default() -> Self {
        Self::Idle { generation: 0 }
    }
}

impl ShapeAuthoringState {
    pub(super) fn is_active(&self) -> bool {
        !matches!(self, Self::Idle { .. })
    }

    pub(super) fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Extracting { .. }
                | Self::ApplyingInsert { .. }
                | Self::ApplyingReplacement { .. }
        )
    }

    pub(super) fn is_idle(&self) -> bool {
        matches!(self, Self::Idle { .. })
    }

    pub(super) fn extracting_for(&self, stage_id: Option<&StageId>) -> bool {
        matches!(
            self,
            Self::Extracting { source, .. } if source.stage_id() == stage_id
        )
    }

    pub(super) fn new_stage_context(&self) -> Option<(ModeSessionId, u64)> {
        match self {
            Self::SelectingNewStageRoi {
                mode_session_id,
                source_draft_version,
                ..
            }
            | Self::Extracting {
                mode_session_id,
                source_draft_version,
                source: ShapeExtractionSource::NewStage { .. },
                ..
            } => Some((*mode_session_id, *source_draft_version)),
            _ => None,
        }
    }

    pub(super) fn begin_new_roi(
        &mut self,
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
        color_active: bool,
    ) -> bool {
        let Self::Idle { generation } = self else {
            return false;
        };
        if color_active {
            return false;
        }
        *self = Self::SelectingNewStageRoi {
            generation: *generation,
            mode_session_id,
            source_draft_version,
        };
        true
    }

    pub(super) fn begin_extraction(
        &mut self,
        mode_session_id: ModeSessionId,
        source_draft_version: u64,
        source: ShapeExtractionSource,
        color_active: bool,
    ) -> Option<u64> {
        if color_active || !self.can_extract(mode_session_id, source_draft_version, &source) {
            return None;
        }
        let generation = self.generation();
        *self = Self::Extracting {
            generation,
            mode_session_id,
            source_draft_version,
            source,
        };
        Some(generation)
    }

    fn can_extract(
        &self,
        session: ModeSessionId,
        version: u64,
        source: &ShapeExtractionSource,
    ) -> bool {
        match self {
            Self::Idle { .. } => matches!(source, ShapeExtractionSource::ExistingStage { .. }),
            Self::SelectingNewStageRoi {
                mode_session_id,
                source_draft_version,
                ..
            } => {
                *mode_session_id == session
                    && *source_draft_version == version
                    && matches!(source, ShapeExtractionSource::NewStage { .. })
            }
            _ => false,
        }
    }

    pub(super) fn receive(&mut self, generation: u64, candidate: ShapeTemplateCandidate) -> bool {
        let Self::Extracting {
            generation: expected_generation,
            mode_session_id,
            source_draft_version,
            source,
        } = self
        else {
            return false;
        };
        if generation != *expected_generation
            || candidate.token().mode_session_id() != *mode_session_id
            || candidate.token().draft_version() != *source_draft_version
            || !candidate_matches_source(&candidate, source)
        {
            return false;
        }
        let source = source.clone();
        *self = Self::CandidatePreview {
            generation,
            source,
            candidate,
        };
        true
    }

    pub(super) fn extraction_failed(&mut self, generation: u64) {
        let Self::Extracting {
            generation: current,
            mode_session_id,
            source_draft_version,
            source,
        } = self
        else {
            return;
        };
        if *current != generation {
            return;
        }
        if matches!(source, ShapeExtractionSource::NewStage { .. }) {
            *self = Self::SelectingNewStageRoi {
                generation: generation.wrapping_add(1),
                mode_session_id: *mode_session_id,
                source_draft_version: *source_draft_version,
            };
        } else {
            self.invalidate();
        }
    }

    pub(super) fn candidate(&self) -> Option<&ShapeTemplateCandidate> {
        match self {
            Self::CandidatePreview { candidate, .. }
            | Self::ApplyingInsert { candidate, .. }
            | Self::ApplyingReplacement { candidate, .. } => Some(candidate),
            _ => None,
        }
    }

    pub(super) fn cancel(&mut self) -> bool {
        if matches!(
            self,
            Self::Idle { .. } | Self::ApplyingInsert { .. } | Self::ApplyingReplacement { .. }
        ) {
            return false;
        }
        self.invalidate();
        true
    }

    pub(super) fn begin_apply_insert(&mut self, stage_id: StageId) -> bool {
        let Self::CandidatePreview {
            generation,
            source,
            candidate,
        } = self
        else {
            return false;
        };
        if candidate.token().stage_id().is_some() {
            return false;
        }
        let generation = *generation;
        let source = source.clone();
        let candidate = candidate.clone();
        *self = Self::ApplyingInsert {
            generation,
            source,
            candidate,
            inserted_stage_id: stage_id,
            observation: ModifyObservation::start(),
        };
        true
    }

    pub(super) fn begin_apply_replacement(&mut self) -> bool {
        let Self::CandidatePreview {
            generation,
            candidate,
            ..
        } = self
        else {
            return false;
        };
        let Some(stage_id) = candidate.token().stage_id().cloned() else {
            return false;
        };
        let generation = *generation;
        let candidate = candidate.clone();
        *self = Self::ApplyingReplacement {
            generation,
            candidate,
            stage_id,
            observation: ModifyObservation::start(),
        };
        true
    }

    pub(super) fn observe_modify_response(
        &mut self,
        response: &ModifyDraftResponse,
    ) -> ModifyOutcome {
        let Some(observation) = self.observation_mut() else {
            return ModifyOutcome::PendingOrComplete(false);
        };
        let outcome = observation.observe_response(response);
        if matches!(outcome, ModifyOutcome::Failed(_)) {
            match self {
                Self::ApplyingInsert {
                    generation,
                    source,
                    candidate,
                    ..
                } => {
                    *self = Self::CandidatePreview {
                        generation: *generation,
                        source: source.clone(),
                        candidate: candidate.clone(),
                    };
                }
                _ => self.invalidate(),
            }
        }
        outcome
    }

    pub(super) fn observe_snapshot(&mut self, version: u64) -> Option<StageId> {
        let observation = self.observation_mut()?;
        observation.observe_snapshot(version);
        if !observation.is_complete() {
            return None;
        }
        let selected = match self {
            Self::ApplyingInsert {
                inserted_stage_id, ..
            } => Some(inserted_stage_id.clone()),
            Self::ApplyingReplacement { .. } => None,
            _ => unreachable!(),
        };
        self.invalidate();
        selected
    }

    pub(super) fn reconcile(
        &mut self,
        screen: Option<&EditScreenSnapshot>,
        selected: Option<&StageId>,
        preview_size: Option<(u32, u32)>,
    ) {
        if !self.valid_for(screen, selected, preview_size) {
            self.invalidate();
        }
    }

    fn valid_for(
        &self,
        screen: Option<&EditScreenSnapshot>,
        selected: Option<&StageId>,
        preview_size: Option<(u32, u32)>,
    ) -> bool {
        let Some(screen) = screen else {
            return matches!(self, Self::Idle { .. });
        };
        let (session, version, stage_id, candidate) = match self {
            Self::Idle { .. } => return true,
            Self::SelectingNewStageRoi {
                mode_session_id,
                source_draft_version,
                ..
            } => (*mode_session_id, *source_draft_version, None, None),
            Self::Extracting {
                mode_session_id,
                source_draft_version,
                source,
                ..
            } => (
                *mode_session_id,
                *source_draft_version,
                source.stage_id(),
                None,
            ),
            Self::CandidatePreview {
                source, candidate, ..
            } => (
                candidate.token().mode_session_id(),
                candidate.token().draft_version(),
                source.stage_id(),
                Some(candidate),
            ),
            Self::ApplyingInsert { candidate, .. } => (
                candidate.token().mode_session_id(),
                candidate.token().draft_version(),
                None,
                Some(candidate),
            ),
            Self::ApplyingReplacement {
                candidate,
                stage_id,
                ..
            } => (
                candidate.token().mode_session_id(),
                candidate.token().draft_version(),
                Some(stage_id),
                Some(candidate),
            ),
        };
        let version_valid = if matches!(
            self,
            Self::ApplyingInsert { .. } | Self::ApplyingReplacement { .. }
        ) {
            screen.draft.draft_version >= version
        } else {
            screen.draft.draft_version == version
        };
        if session != screen.mode_session_id || !version_valid {
            return false;
        }
        if let Some(stage_id) = stage_id
            && (selected != Some(stage_id)
                || !screen
                    .draft
                    .channels
                    .iter()
                    .filter(|channel| {
                        candidate.is_none_or(|value| value.channel_id() == &channel.channel_id)
                    })
                    .flat_map(|channel| &channel.stages)
                    .any(|stage| {
                        stage.stage_id == *stage_id
                            && matches!(
                                screen.draft.editors.get(&stage.stage_id),
                                Some(crate::application::editing::EditorValues::Shape(..))
                            )
                    }))
        {
            return false;
        }
        candidate.is_none_or(|candidate| {
            preview_size
                == Some((
                    candidate.source_frame().image().width().get(),
                    candidate.source_frame().image().height().get(),
                ))
        })
    }

    fn observation_mut(&mut self) -> Option<&mut ModifyObservation> {
        match self {
            Self::ApplyingInsert { observation, .. }
            | Self::ApplyingReplacement { observation, .. } => Some(observation),
            _ => None,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            Self::Idle { generation }
            | Self::SelectingNewStageRoi { generation, .. }
            | Self::Extracting { generation, .. }
            | Self::CandidatePreview { generation, .. }
            | Self::ApplyingInsert { generation, .. }
            | Self::ApplyingReplacement { generation, .. } => *generation,
        }
    }

    pub(super) fn clear(&mut self) {
        self.invalidate();
    }

    fn invalidate(&mut self) {
        *self = Self::Idle {
            generation: self.generation().wrapping_add(1),
        };
    }
}

fn candidate_matches_source(
    candidate: &ShapeTemplateCandidate,
    source: &ShapeExtractionSource,
) -> bool {
    !matches!(source,ShapeExtractionSource::NewStage{channel_id,..} if channel_id!=candidate.channel_id())
        && candidate.search_roi == *source.search_roi()
        && candidate.preprocessing == *source.preprocessing()
        && candidate.token().stage_id() == source.stage_id()
}

trait SourceFields {
    fn search_roi(&self) -> &crate::domain::geometry::NormalizedRoi;
    fn preprocessing(&self) -> &crate::app_controller::message::ShapePreprocessing;
    fn stage_id(&self) -> Option<&StageId>;
}
impl SourceFields for ShapeExtractionSource {
    fn search_roi(&self) -> &crate::domain::geometry::NormalizedRoi {
        match self {
            Self::NewStage { search_roi, .. } | Self::ExistingStage { search_roi, .. } => {
                search_roi
            }
        }
    }
    fn preprocessing(&self) -> &crate::app_controller::message::ShapePreprocessing {
        match self {
            Self::NewStage { preprocessing, .. } | Self::ExistingStage { preprocessing, .. } => {
                preprocessing
            }
        }
    }
    fn stage_id(&self) -> Option<&StageId> {
        match self {
            Self::NewStage { .. } => None,
            Self::ExistingStage { stage_id, .. } => Some(stage_id),
        }
    }
}

#[cfg(test)]
mod tests;
