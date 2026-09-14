//! Serialized application editing and candidate authority checks.
use super::*;
use crate::application::editing::{CandidateStore, EditRequest, StoredCandidate};

pub(super) fn edit_draft(
    state: &mut AppState,
    version: u64,
    request: &EditRequest,
    candidates: &mut CandidateStore,
    registry: &OperatorPresentationRegistry,
    manager: &SchemeManager,
) -> ModifyDraftResponse {
    let AppState::EditMode(edit) = state else {
        return ModifyDraftResponse::InvalidMode(InvalidMode {
            command: super::super::message::AppCommandKind::ModifyDraft,
            actual: state.mode(),
            expected: AppMode::EditMode,
        });
    };
    if edit.draft_version != version {
        return ModifyDraftResponse::DraftVersionConflict {
            expected: version,
            actual: edit.draft_version,
        };
    }
    let token = match request {
        EditRequest::ConfirmColor { token } | EditRequest::ConfirmShape { token, .. } => {
            Some(token)
        }
        _ => None,
    };
    let candidate = candidates.current();
    if let Some(token) = token
        && (token.mode_session_id() != edit.mode_session_id
            || token.draft_version() != version
            || !candidate
                .as_ref()
                .is_some_and(|candidate| candidate.token() == token))
    {
        return ModifyDraftResponse::ConfigInvalid {
            location: crate::scheme::ConfigLocation::Root,
            code: crate::application::editing::STALE_AUTHORING_CODE.into(),
            diagnostic: "authoring candidate is stale or already consumed".into(),
        };
    }
    let mutation = match registry.edit(&edit.draft_config, request, candidate.as_deref()) {
        Ok(mutation) => mutation,
        Err(reason) => return invalid_request(reason),
    };
    match manager.apply_mutation(&edit.draft_config, mutation) {
        Ok(config) => {
            edit.draft_config = config;
            edit.draft_version = edit
                .draft_version
                .checked_add(1)
                .expect("draft_version exhausted");
            candidates.clear();
            ModifyDraftResponse::DraftModified(edit.draft_version)
        }
        Err(AppCommandError::ConfigInvalid {
            location,
            code,
            diagnostic,
        }) => ModifyDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        },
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
        || edit
            .draft_config
            .stages
            .iter()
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
