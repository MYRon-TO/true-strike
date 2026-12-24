use super::*;

fn completion_state(session: ModeSessionId, version: u64, config: &[u8]) -> AppState {
    AppState::EditMode(EditMode {
        mode_session_id: session,
        config_path: "synthetic.json".into(),
        draft_config: crate::scheme::codec::decode(config).unwrap(),
        draft_version: version,
        draft_content_id: Default::default(),
        feedback: Default::default(),
    })
}

fn guarded_completion(
    state: &AppState,
    session: ModeSessionId,
    version: u64,
    stage: Option<crate::domain::id::StageId>,
) -> (ExtractShapeTemplateResponse, std::sync::Weak<Frame>) {
    let source = frame(99);
    let weak = Arc::downgrade(&source);
    let response = super::driver::shape_completion_response(
        ApplicationLifecycle::Running,
        state,
        session,
        version,
        &main_channel(),
        stage.as_ref(),
        &crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
        || {
            super::driver::shape_response(
                ExtractionOutcome::Completed(extraction()),
                session,
                version,
                main_channel(),
                stage.clone(),
                roi(),
                preprocessing(),
                source,
            )
        },
    );
    (response, weak)
}

#[test]
fn completion_revalidation_is_ordered_and_releases_rejected_resources() {
    let sessions = crate::domain::id::ModeSessionIdGenerator::new();
    let accepted_session = sessions.next();
    let other_session = sessions.next();
    let stage = crate::domain::id::StageId::new("shape").unwrap();

    let non_edit = AppState::Home(Home);
    let (response, weak) = guarded_completion(&non_edit, accepted_session, 4, Some(stage.clone()));
    assert!(matches!(
        response,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    assert!(weak.upgrade().is_none());

    let state = completion_state(accepted_session, 4, SHAPE_STAGE);
    let (response, weak) = guarded_completion(&state, other_session, 3, Some(stage.clone()));
    assert!(matches!(
        response,
        ExtractShapeTemplateResponse::InvalidMode(_)
    ));
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(&state, accepted_session, 3, Some(stage.clone()));
    assert_eq!(
        response,
        ExtractShapeTemplateResponse::DraftVersionConflict {
            expected: 3,
            actual: 4
        }
    );
    assert!(weak.upgrade().is_none());

    let removed = completion_state(accepted_session, 4, VALID_EMPTY);
    let (response, weak) = guarded_completion(&removed, accepted_session, 4, Some(stage.clone()));
    assert_eq!(
        response,
        ExtractShapeTemplateResponse::StageNotFound(stage.clone())
    );
    assert!(weak.upgrade().is_none());

    let mut changed = completion_state(accepted_session, 4, SHAPE_STAGE);
    let AppState::EditMode(edit) = &mut changed else {
        unreachable!()
    };
    edit.draft_config.channels[0].stages[0].operator_id =
        crate::domain::id::OperatorId::new("changed").unwrap();
    let (response, weak) = guarded_completion(&changed, accepted_session, 4, Some(stage));
    assert!(
        matches!(response, ExtractShapeTemplateResponse::OperatorMismatch { actual_operator_id, .. } if actual_operator_id.as_str() == "changed")
    );
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(&removed, accepted_session, 4, None);
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert!(weak.upgrade().is_some());
    drop(candidate);
    assert!(weak.upgrade().is_none());

    let (response, weak) = guarded_completion(
        &state,
        accepted_session,
        4,
        Some(crate::domain::id::StageId::new("shape").unwrap()),
    );
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("{response:?}")
    };
    assert!(weak.upgrade().is_some());
    drop(candidate);
    assert!(weak.upgrade().is_none());
}
