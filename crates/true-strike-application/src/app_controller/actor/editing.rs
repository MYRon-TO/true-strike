//! Serialized application editing and candidate authority checks.
use super::*;
use crate::application::editing::{CandidateStore, EditRequest, StoredCandidate};

pub(super) struct DraftChange {
    config: InspectionSchemeConfig,
    version: u64,
    pub removed: Option<ChannelId>,
}

impl DraftChange {
    pub fn commit(
        self,
        state: &mut AppState,
        candidates: &mut CandidateStore,
    ) -> ModifyDraftResponse {
        let AppState::EditMode(edit) = state else {
            unreachable!()
        };
        if edit.draft_config != self.config {
            edit.draft_content_id.advance();
        }
        edit.draft_config = self.config;
        edit.draft_version = self.version;
        candidates.clear();
        ModifyDraftResponse::DraftModified(self.version)
    }
}

pub(super) enum DraftInput {
    Mutation(DraftMutation),
    Edit(EditRequest),
}

pub(super) fn prepare_change(
    state: &AppState,
    version: u64,
    input: DraftInput,
    candidates: &CandidateStore,
    registry: &OperatorPresentationRegistry,
    manager: &SchemeManager,
) -> Result<DraftChange, ModifyDraftResponse> {
    let AppState::EditMode(edit) = state else {
        return Err(ModifyDraftResponse::InvalidMode(InvalidMode {
            command: super::super::message::AppCommandKind::ModifyDraft,
            actual: state.mode(),
            expected: &[AppMode::EditMode],
        }));
    };
    if edit.draft_version != version {
        return Err(ModifyDraftResponse::DraftVersionConflict {
            expected: version,
            actual: edit.draft_version,
        });
    }
    let mutation = match input {
        DraftInput::Mutation(mutation) => mutation,
        DraftInput::Edit(request) => {
            let candidate = candidates.current();
            let confirmation = match &request {
                EditRequest::ConfirmColor { token, channel_id } => {
                    Some((token, channel_id, !candidates.new_color))
                }
                EditRequest::ConfirmShape {
                    token,
                    channel_id,
                    stage_id,
                    ..
                } => Some((
                    token,
                    channel_id,
                    token.stage_id().is_none_or(|id| id == stage_id),
                )),
                _ => None,
            };
            if let Some((token, channel_id, valid_target)) = confirmation
                && (!valid_target
                    || token.channel_id() != channel_id
                    || token.mode_session_id() != edit.mode_session_id
                    || token.draft_version() != version
                    || !candidate
                        .as_ref()
                        .is_some_and(|candidate| candidate.token() == token))
            {
                return Err(ModifyDraftResponse::ConfigInvalid {
                    location: crate::scheme::ConfigLocation::Root,
                    code: crate::application::editing::STALE_AUTHORING_CODE.into(),
                    diagnostic: "authoring candidate is stale or does not match the target".into(),
                });
            }
            registry
                .edit(&edit.draft_config, &request, candidate.as_deref())
                .map_err(invalid_request)?
        }
    };
    let removed = match &mutation {
        DraftMutation::RemoveChannel(id) => Some(id.clone()),
        _ => None,
    };
    match manager.apply_mutation(&edit.draft_config, mutation) {
        Ok(config) => Ok(DraftChange {
            config,
            version: version.checked_add(1).expect("draft_version exhausted"),
            removed,
        }),
        Err(AppCommandError::ConfigInvalid {
            location,
            code,
            diagnostic,
        }) => Err(ModifyDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        }),
        Err(error) => panic!("mutation returned unrelated error: {error:?}"),
    }
}

fn invalid_request(reason: &str) -> ModifyDraftResponse {
    ModifyDraftResponse::ConfigInvalid {
        location: crate::scheme::ConfigLocation::Root,
        code: "application.edit.invalid_request".into(),
        diagnostic: reason.into(),
    }
}

pub(super) fn confirm_color_for_insert(
    state: &AppState,
    request: &crate::application::authoring::ConfirmAuthoring,
    candidates: &mut CandidateStore,
) -> crate::application::editing::ConfirmColorFormResponse {
    use crate::application::editing::AuthoringConfirmationFailure::StaleCandidate;
    let token = request.token();
    let AppState::EditMode(edit) = state else {
        return Err(StaleCandidate);
    };
    if token.mode_session_id() != edit.mode_session_id
        || token.draft_version() != edit.draft_version
        || !candidates.new_color
        || !edit
            .draft_config
            .channels
            .iter()
            .any(|c| &c.channel_id == token.channel_id())
        || edit
            .draft_config
            .channels
            .iter()
            .flat_map(|c| &c.stages)
            .any(|stage| Some(&stage.stage_id) == token.stage_id())
    {
        return Err(StaleCandidate);
    }
    let candidate = candidates.current().ok_or(StaleCandidate)?;
    let StoredCandidate::Color(candidate) = &*candidate else {
        return Err(StaleCandidate);
    };
    if candidate.token() != token {
        return Err(StaleCandidate);
    }
    candidates.clear();
    Ok(candidate.clone())
}
