//! Pure local lifecycle for an extracted color target candidate.

use crate::{
    app_controller::{
        message::ColorTargetCandidate,
        snapshot::{EditScreenSnapshot, Screen},
    },
    application::editing::{EditRequest, EditorValues},
    domain::id::{ModeSessionId, StageId},
};

#[cfg(test)]
use crate::scheme::{FiniteF64, ParameterValue};

#[derive(Clone, Debug, Default)]
pub(super) enum ColorExtractionState {
    #[default]
    Idle,
    Extracting {
        stage_id: StageId,
        source_draft_version: u64,
    },
    Candidate(ColorTargetCandidate),
    Applying(ColorTargetCandidate),
}

impl ColorExtractionState {
    pub(super) fn is_busy(&self) -> bool {
        matches!(self, Self::Extracting { .. } | Self::Applying(_))
    }

    pub(super) fn begin(&mut self, stage_id: StageId, source_draft_version: u64) -> bool {
        if !matches!(self, Self::Idle) {
            return false;
        }
        *self = Self::Extracting {
            stage_id,
            source_draft_version,
        };
        true
    }

    pub(super) fn receive(&mut self, candidate: ColorTargetCandidate) -> bool {
        let Self::Extracting {
            stage_id,
            source_draft_version,
        } = self
        else {
            return false;
        };
        if candidate.stage_id() != stage_id
            || candidate.token().draft_version() != *source_draft_version
        {
            return false;
        }
        *self = Self::Candidate(candidate);
        true
    }

    pub(super) fn cancel(&mut self) -> bool {
        if matches!(self, Self::Extracting { .. } | Self::Candidate(_)) {
            *self = Self::Idle;
            true
        } else {
            false
        }
    }

    pub(super) fn confirm(
        &mut self,
        screen: &EditScreenSnapshot,
        selected: Option<&StageId>,
    ) -> Option<EditRequest> {
        let Self::Candidate(candidate) = self else {
            return None;
        };
        let applicable = candidate.token().mode_session_id() == screen.mode_session_id
            && candidate.token().draft_version() == screen.draft.draft_version
            && selected == Some(candidate.stage_id());
        let mutation = applicable
            .then(|| mutation_for_candidate(screen, candidate))
            .flatten();
        if let Some(mutation) = mutation {
            let Self::Candidate(candidate) = std::mem::take(self) else {
                unreachable!()
            };
            *self = Self::Applying(candidate);
            Some(mutation)
        } else {
            *self = Self::Idle;
            None
        }
    }

    pub(super) fn finish_apply(&mut self) {
        if matches!(self, Self::Applying(_)) {
            *self = Self::Idle;
        }
    }

    pub(super) fn extraction_failed(&mut self) {
        if matches!(self, Self::Extracting { .. }) {
            *self = Self::Idle;
        }
    }

    pub(super) fn reconcile(
        &mut self,
        screen: Option<&EditScreenSnapshot>,
        selected: Option<&StageId>,
        new_color_stage: bool,
    ) {
        let valid = match self {
            Self::Idle => true,
            Self::Extracting {
                stage_id,
                source_draft_version,
            } => {
                screen.is_some_and(|s| s.draft.draft_version == *source_draft_version)
                    && stage_is_valid(screen, selected, stage_id, None, new_color_stage)
            }
            Self::Candidate(candidate) | Self::Applying(candidate) => {
                screen.is_some_and(|s| {
                    s.draft.draft_version == candidate.token().draft_version()
                        && s.draft
                            .channels
                            .iter()
                            .any(|channel| &channel.channel_id == candidate.channel_id())
                }) && stage_is_valid(
                    screen,
                    selected,
                    candidate.stage_id(),
                    Some(candidate.token().mode_session_id()),
                    new_color_stage,
                )
            }
        };
        if !valid {
            *self = Self::Idle;
        }
    }

    pub(super) fn take_new_candidate(
        &mut self,
        screen: &EditScreenSnapshot,
        expected_stage_id: &StageId,
    ) -> Option<ColorTargetCandidate> {
        let Self::Candidate(candidate) = self else {
            return None;
        };
        let valid = candidate.token().mode_session_id() == screen.mode_session_id
            && candidate.token().draft_version() == screen.draft.draft_version
            && candidate.stage_id() == expected_stage_id;
        if !valid {
            *self = Self::Idle;
            return None;
        }
        let Self::Candidate(candidate) = std::mem::take(self) else {
            unreachable!()
        };
        Some(candidate)
    }

    pub(super) fn candidate(&self) -> Option<&ColorTargetCandidate> {
        match self {
            Self::Candidate(candidate) | Self::Applying(candidate) => Some(candidate),
            _ => None,
        }
    }

    pub(super) fn target_stage_id(&self) -> Option<&StageId> {
        match self {
            Self::Extracting { stage_id, .. } => Some(stage_id),
            Self::Candidate(candidate) | Self::Applying(candidate) => Some(candidate.stage_id()),
            Self::Idle => None,
        }
    }
}

fn stage_is_valid(
    screen: Option<&EditScreenSnapshot>,
    selected: Option<&StageId>,
    stage_id: &StageId,
    session: Option<ModeSessionId>,
    new_color_stage: bool,
) -> bool {
    let Some(screen) = screen else { return false };
    if session.is_some_and(|session| session != screen.mode_session_id) {
        return false;
    }
    let existing_stage = selected == Some(stage_id)
        && screen
            .draft
            .channels
            .iter()
            .flat_map(|channel| &channel.stages)
            .any(|stage| {
                stage.stage_id == *stage_id
                    && matches!(
                        screen.draft.editors.get(&stage.stage_id),
                        Some(EditorValues::Color(_))
                    )
            });
    let pending_new_stage = new_color_stage
        && !screen
            .draft
            .channels
            .iter()
            .flat_map(|channel| &channel.stages)
            .any(|stage| &stage.stage_id == stage_id);
    existing_stage || pending_new_stage
}

fn mutation_for_candidate(
    screen: &EditScreenSnapshot,
    candidate: &ColorTargetCandidate,
) -> Option<EditRequest> {
    super::edit::stages(&screen.draft, Some(candidate.channel_id()))
        .iter()
        .find(|stage| {
            &stage.stage_id == candidate.stage_id()
                && &stage.operator_id == candidate.token().operator_id()
                && matches!(
                    screen.draft.editors.get(&stage.stage_id),
                    Some(EditorValues::Color(_))
                )
        })?;
    Some(EditRequest::ConfirmColor {
        channel_id: candidate.channel_id().clone(),
        token: candidate.token().clone(),
    })
}

pub(super) fn edit_screen(screen: &Screen) -> Option<&EditScreenSnapshot> {
    match screen {
        Screen::Edit(screen) => Some(screen),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use super::super::form::COLOR_MEAN_MATCH_OPERATOR_ID;
    use super::*;
    use crate::{
        app_controller::snapshot::DraftConfigSnapshot,
        domain::{
            frame::{Frame, Rgb8Image},
            id::{FrameIdGenerator, ModeSessionIdGenerator, OperatorId, SchemeId},
            time::UtcTimestamp,
        },
        scheme::{DecisionRule, NormalizedRoi, StageConfig},
    };

    fn parameters() -> ParameterValue {
        let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
        ParameterValue::Object(vec![
            (
                "roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), f(0.1)),
                    ("y".into(), f(0.1)),
                    ("width".into(), f(0.3)),
                    ("height".into(), f(0.3)),
                ]),
            ),
            (
                "target".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(1.0)),
                    ("s".into(), f(0.2)),
                    ("v".into(), f(0.3)),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(10.0)),
                    ("s".into(), f(0.1)),
                    ("v".into(), f(0.2)),
                ]),
            ),
        ])
    }

    fn screen(session: ModeSessionId, version: u64, operator: &str) -> EditScreenSnapshot {
        EditScreenSnapshot {
            mode_session_id: session,
            config_path: PathBuf::from("draft.json"),
            draft: DraftConfigSnapshot {
                draft_content_id: Default::default(),
                editors: [(
                    StageId::new("color").unwrap(),
                    if operator == COLOR_MEAN_MATCH_OPERATOR_ID {
                        EditorValues::Color(
                            super::super::form::ColorMeanMatchForm::from_parameters(&parameters())
                                .unwrap()
                                .edit_values()
                                .unwrap(),
                        )
                    } else {
                        EditorValues::Unsupported
                    },
                )]
                .into(),
                draft_version: version,
                scheme_id: SchemeId::new("scheme").unwrap(),
                revision: 0,
                name: "draft".into(),
                channels: crate::gui::test_channels(vec![StageConfig {
                    stage_id: StageId::new("color").unwrap(),
                    display_name: "Color".into(),
                    operator_id: OperatorId::new(operator).unwrap(),
                    enabled: true,
                    parameters: parameters(),
                }]),
                decision_rule: DecisionRule::AlwaysPass,
            },
            latest_accepted: None,
            presentation_source: None,
            presentation: None,
        }
    }

    fn candidate(session: ModeSessionId, version: u64) -> ColorTargetCandidate {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ));
        ColorTargetCandidate::new(
            crate::application::authoring::AuthoringToken::new(
                session,
                version,
                crate::gui::main_channel(),
                frame.frame_id(),
                crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
                Some(StageId::new("color").unwrap()),
            ),
            NormalizedRoi {
                x: 0.1,
                y: 0.2,
                width: 0.3,
                height: 0.4,
            },
            frame,
            1.0,
            2.0,
            3.0,
            220.0,
            0.7,
            0.8,
            1,
        )
    }

    #[test]
    fn legal_path_and_duplicate_messages_are_closed() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = ColorExtractionState::Idle;
        let stage = StageId::new("color").unwrap();
        assert!(state.begin(stage.clone(), 4));
        assert!(state.is_busy());
        assert!(!state.begin(stage.clone(), 4));
        assert!(state.receive(candidate(session, 4)));
        assert!(!state.is_busy());
        assert!(!state.receive(candidate(session, 4)));
        assert!(
            state
                .confirm(
                    &screen(session, 4, COLOR_MEAN_MATCH_OPERATOR_ID),
                    Some(&stage)
                )
                .is_some()
        );
        assert!(state.is_busy());
        assert!(
            state
                .confirm(
                    &screen(session, 4, COLOR_MEAN_MATCH_OPERATOR_ID),
                    Some(&stage)
                )
                .is_none()
        );
        state.finish_apply();
        assert!(matches!(state, ColorExtractionState::Idle));
    }

    #[test]
    fn cancel_is_local_for_extracting_and_candidate() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = ColorExtractionState::Idle;
        assert!(!state.cancel());
        state.begin(StageId::new("color").unwrap(), 1);
        assert!(state.cancel());
        assert!(matches!(state, ColorExtractionState::Idle));
        state.begin(StageId::new("color").unwrap(), 1);
        state.receive(candidate(session, 1));
        assert!(state.cancel());
        assert!(matches!(state, ColorExtractionState::Idle));
    }

    #[test]
    fn candidate_does_not_enter_authoritative_form_before_snapshot() {
        let session = ModeSessionIdGenerator::new().next();
        let screen = screen(session, 1, COLOR_MEAN_MATCH_OPERATOR_ID);
        let form = crate::gui::edit::EditFormState::from_snapshot(
            &screen.draft,
            Some(&crate::gui::main_channel()),
        );
        let before = form.stages[0].parameters.clone();
        let mut state = ColorExtractionState::Idle;
        state.begin(StageId::new("color").unwrap(), 1);
        state.receive(candidate(session, 1));
        assert_eq!(form.stages[0].parameters, before);
        assert!(state.candidate().is_some());
    }

    #[test]
    fn confirm_sends_one_token_and_does_not_modify_snapshot_parameters() {
        let session = ModeSessionIdGenerator::new().next();
        let screen = screen(session, 2, COLOR_MEAN_MATCH_OPERATOR_ID);
        let original = screen.draft.channels[0].stages[0].parameters.clone();
        let stage = StageId::new("color").unwrap();
        let mut state = ColorExtractionState::Idle;
        state.begin(stage.clone(), 2);
        state.receive(candidate(session, 2));
        let EditRequest::ConfirmColor { token, .. } = state.confirm(&screen, Some(&stage)).unwrap()
        else {
            panic!("wrong request");
        };
        assert_eq!(token.stage_id(), Some(&stage));
        assert_eq!(token.draft_version(), 2);
        assert_eq!(screen.draft.channels[0].stages[0].parameters, original);
        assert!(state.confirm(&screen, Some(&stage)).is_none());
    }

    #[test]
    fn stale_version_session_or_selection_rejects_and_clears() {
        let sessions = ModeSessionIdGenerator::new();
        let session = sessions.next();
        let other_session = sessions.next();
        for (screen, selected) in [
            (
                screen(session, 3, COLOR_MEAN_MATCH_OPERATOR_ID),
                Some(StageId::new("color").unwrap()),
            ),
            (
                screen(other_session, 2, COLOR_MEAN_MATCH_OPERATOR_ID),
                Some(StageId::new("color").unwrap()),
            ),
            (
                screen(session, 2, COLOR_MEAN_MATCH_OPERATOR_ID),
                Some(StageId::new("other").unwrap()),
            ),
        ] {
            let mut state = ColorExtractionState::Idle;
            state.begin(StageId::new("color").unwrap(), 2);
            state.receive(candidate(session, 2));
            assert!(state.confirm(&screen, selected.as_ref()).is_none());
            assert!(matches!(state, ColorExtractionState::Idle));
        }
    }

    #[test]
    fn lifecycle_reconcile_clears_but_frame_refresh_does_not() {
        let session = ModeSessionIdGenerator::new().next();
        let stage = StageId::new("color").unwrap();
        let mut state = ColorExtractionState::Idle;
        state.begin(stage.clone(), 1);
        state.receive(candidate(session, 1));
        let frame_id = state.candidate().unwrap().token().frame_id();
        assert_eq!(state.candidate().unwrap().token().frame_id(), frame_id);
        state.reconcile(Some(&screen(session, 1, "other")), Some(&stage), false);
        assert!(matches!(state, ColorExtractionState::Idle));
        for invalid in [None, Some(screen(session, 1, COLOR_MEAN_MATCH_OPERATOR_ID))] {
            state.begin(stage.clone(), 1);
            state.receive(candidate(session, 1));
            let selected = invalid.as_ref().map(|_| StageId::new("other").unwrap());
            state.reconcile(invalid.as_ref(), selected.as_ref(), false);
            assert!(matches!(state, ColorExtractionState::Idle));
        }
    }
}
