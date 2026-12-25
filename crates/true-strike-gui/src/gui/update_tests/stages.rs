use super::*;
use workspace::Action;

#[tokio::test]
async fn shape_replacement_commits_source_but_keeps_unsubmitted_matching_fields() {
    for reply_first in [false, true] {
        let (mut shell, sender) = edit_channels::fixture();
        let _ = update(
            &mut shell,
            Message::Channel(channels::Action::Select(main_channel())),
        );
        let stage = shell.stage_selection.selected().unwrap().clone();
        let session = shell.edit_session_id.unwrap();
        let candidate = shape_candidate(Some(stage.clone())).with_test_context(session, 4);
        shell.shape_form = shape_form();
        shell.shape_form.maximum_rotation_deg = "invalid".into();
        shell.shape_form.maximum_translation_x_px = "31".into();
        let (search_roi, preprocessing) = shell.shape_form.extraction_values().unwrap();
        let generation = shell
            .shape_authoring
            .begin_extraction(
                session,
                4,
                ShapeExtractionSource::ExistingStage {
                    stage_id: stage.clone(),
                    search_roi,
                    preprocessing,
                },
                false,
            )
            .unwrap();
        let panel = layout::Panel::Observation;
        let _ = update(
            &mut shell,
            Message::Layout(layout::Message::Collapse(panel)),
        );
        let _ = update(
            &mut shell,
            Message::ShapeExtracted(
                generation,
                ExtractShapeTemplateResponse::Candidate(candidate),
            ),
        );
        assert_eq!(shell.workspace.source, observation::Source::Live);
        assert_eq!(
            shell.workspace.layout.visibility(panel),
            layout::Visibility::Collapsed
        );
        let _ = update(&mut shell, Message::Workspace(Action::ViewCandidate(true)));
        assert_eq!(shell.workspace.source, observation::Source::Candidate);
        assert_eq!(
            shell.workspace.layout.visibility(panel),
            layout::Visibility::Expanded
        );
        assert_eq!(shell.stage_selection.selected(), Some(&stage));
        assert_eq!(
            update(&mut shell, Message::ConfirmShapeCandidate).units(),
            1
        );
        let Some(EditRequest::ConfirmShape { values, .. }) = &shell.workspace.submitting else {
            panic!()
        };
        assert_ne!(values.low_threshold, preprocessing.low_threshold);
        let reply = Message::Modified(ModifyDraftResponse::DraftModified(5));
        if reply_first {
            let _ = update(&mut shell, reply.clone());
        }
        sender.send_modify(|snapshot| {
            let Screen::Edit(screen) = &mut snapshot.screen else {
                panic!()
            };
            screen.draft.draft_version = 5;
            let Some(EditorValues::Shape(values, _)) = screen.draft.editors.get_mut(&stage) else {
                panic!()
            };
            values.low_threshold = preprocessing.low_threshold;
            values.high_threshold = preprocessing.high_threshold;
        });
        let _ = update(&mut shell, Message::Refresh);
        if !reply_first {
            let _ = update(&mut shell, reply);
        }
        assert!(shell.shape_authoring.is_idle());
        assert_eq!(shell.workspace.source, observation::Source::Live);
        assert!(shell.workspace.conflicts.is_empty());
        assert_eq!(
            workspace::dirty(&shell),
            vec![workspace::Unit::Parameters(stage)]
        );
        assert_eq!(shell.shape_form.maximum_rotation_deg, "invalid");
        assert_eq!(shell.shape_form.maximum_translation_x_px, "31");
        assert_eq!(shell.shape_form.preprocessing, shape_form().preprocessing);
        edit_channels::cleanup(shell).await;
    }
}

fn pending_color() -> (Shell, watch::Sender<AppViewSnapshot>, ColorMeanMatchForm) {
    let (mut shell, sender) = edit_channels::fixture();
    let c = candidate();
    let id = c.stage_id().clone();
    let color = ColorMeanMatchForm {
        roi_x: "0".into(),
        roi_y: "0".into(),
        roi_width: "1".into(),
        roi_height: "1".into(),
        target_h_deg: "10".into(),
        target_s: "0.3".into(),
        target_v: "0.4".into(),
        ..Default::default()
    };
    sender.send_modify(|snapshot| {
        let Screen::Edit(screen) = &mut snapshot.screen else {
            panic!()
        };
        let stage = &mut screen.draft.channels[0].stages[0];
        stage.stage_id = id.clone();
        stage.operator_id = c.token().operator_id().clone();
        screen.draft.editors.insert(
            id.clone(),
            EditorValues::Color(color.edit_values().unwrap()),
        );
        screen.draft.draft_version = 5;
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    let session = shell.edit_session_id.unwrap();
    let _ = update(
        &mut shell,
        Message::EditStageField(0, ColorField::RoiX, "0.2".into()),
    );
    assert!(shell.color_extraction.begin(id.clone(), 5));
    let existing = c.with_test_context(session, 5, id);
    let _ = update(
        &mut shell,
        Message::ColorTargetExtracted(ExtractColorTargetResponse::Candidate(existing)),
    );
    assert!(shell.color_extraction.candidate().is_some());
    (shell, sender, color)
}

fn local_color(shell: &Shell) -> &ColorMeanMatchForm {
    shell.edit_form.as_ref().unwrap().stages[0]
        .parameters
        .as_ref()
        .unwrap()
}

#[tokio::test]
async fn existing_color_confirmation_merges_only_unedited_target_components() {
    for reply_first in [false, true] {
        let (mut shell, sender, mut committed) = pending_color();
        let _ = update(&mut shell, Message::SetStageTolerancePercent(0, 73));
        let _ = update(
            &mut shell,
            Message::EditStageField(0, ColorField::TargetS, "0.77".into()),
        );
        let mut expected = local_color(&shell).clone();
        assert_eq!(expected.roi_x, "0.2");
        assert_eq!(expected.tolerance_percent_input.text, "73");
        assert_eq!(expected.target_s, "0.77");
        let candidate = shell.color_extraction.candidate().unwrap();
        let stage = candidate.stage_id().clone();
        let payload = candidate.token().weak_payload();
        committed.set_target(
            candidate.target_h_deg,
            candidate.target_s,
            candidate.target_v,
        );
        assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 1);
        let Some(EditRequest::ConfirmColor { channel_id, token }) = &shell.workspace.submitting
        else {
            panic!()
        };
        assert_eq!(channel_id, &main_channel());
        assert_eq!(token.stage_id(), Some(&stage));
        assert_eq!(token.draft_version(), 5);
        let reply = Message::Modified(ModifyDraftResponse::DraftModified(6));
        if reply_first {
            assert_eq!(update(&mut shell, reply.clone()).units(), 0);
        }
        sender.send_modify(|snapshot| {
            let Screen::Edit(screen) = &mut snapshot.screen else {
                panic!()
            };
            screen.draft.draft_version = 6;
            screen.draft.editors.insert(
                stage.clone(),
                EditorValues::Color(committed.edit_values().unwrap()),
            );
        });
        if !reply_first {
            assert_eq!(update(&mut shell, Message::Refresh).units(), 0);
        }
        assert!(shell.command_in_flight);
        assert_eq!(local_color(&shell), &expected);
        let second = if reply_first { Message::Refresh } else { reply };
        assert_eq!(update(&mut shell, second).units(), 0);
        expected.target_h_deg = committed.target_h_deg;
        expected.target_v = committed.target_v;
        assert_eq!(local_color(&shell), &expected);
        assert_eq!(shell.edit_form.as_ref().unwrap().source_version, 6);
        assert_eq!(
            workspace::dirty(&shell),
            vec![workspace::Unit::Parameters(stage)]
        );
        assert!(shell.workspace.conflicts.is_empty());
        assert!(!shell.workspace.candidate_expired);
        assert!(shell.color_extraction.candidate().is_none());
        assert!(payload.upgrade().is_none());
        assert!(!shell.command_in_flight);
        edit_channels::cleanup(shell).await;
    }
}

#[tokio::test]
async fn unrelated_commit_revokes_pending_color_and_returns_observation_to_live() {
    let (mut shell, sender, _) = pending_color();
    let candidate = shell.color_extraction.candidate().unwrap();
    let stage = candidate.stage_id().clone();
    let payload = candidate.token().weak_payload();
    let before = local_color(&shell).clone();
    let _ = update(&mut shell, Message::Workspace(Action::ViewCandidate(true)));
    assert_eq!(shell.workspace.source, observation::Source::Candidate);
    let _ = update(&mut shell, Message::EditName("renamed".into()));
    assert_eq!(update(&mut shell, Message::SubmitName).units(), 1);
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(6)),
    );
    assert!(shell.color_extraction.candidate().is_some());
    sender.send_modify(|snapshot| {
        let Screen::Edit(screen) = &mut snapshot.screen else {
            panic!()
        };
        screen.draft.name = "renamed".into();
        screen.draft.draft_version = 6;
    });
    let revoke = update(&mut shell, Message::Refresh);
    assert_eq!(revoke.units(), 1);
    // The cancel task is now the only owner of the old token.
    assert!(payload.upgrade().is_some());
    drop(revoke);
    assert!(payload.upgrade().is_none());
    assert!(shell.workspace.candidate_expired);
    assert!(shell.color_extraction.candidate().is_none());
    assert_eq!(shell.workspace.source, observation::Source::Live);
    assert_eq!(shell.stage_selection.selected(), Some(&stage));
    assert_eq!(local_color(&shell), &before);
    assert_eq!(
        workspace::dirty(&shell),
        vec![workspace::Unit::Parameters(stage)]
    );
    assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 0);
    assert!(!shell.command_in_flight);
    assert!(shell.workspace.submitting.is_none());
    assert!(shell.modify_observation.is_none());
    edit_channels::cleanup(shell).await;
}

#[tokio::test]
async fn color_confirmation_binds_committed_or_new_roi_and_rechecks_local_fill() {
    let (mut shell, _sender, color) = pending_color();
    let c = shell.color_extraction.candidate().unwrap().clone();
    let session = shell.edit_session_id.unwrap();
    assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 1);
    assert!(matches!(
        shell.workspace.submitting,
        Some(EditRequest::ConfirmColor { .. })
    ));
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftVersionConflict {
            expected: 5,
            actual: 6,
        }),
    );
    assert!(shell.color_extraction.candidate().is_none());
    assert!(
        shell
            .workspace
            .extraction_note
            .as_ref()
            .unwrap()
            .contains("重新提取")
    );
    assert_eq!(
        shell.edit_form.as_ref().unwrap().stages[0]
            .parameters
            .as_ref()
            .unwrap()
            .roi_x,
        "0.2"
    );
    let _ = update(&mut shell, Message::Workspace(Action::NewStage));
    assert!(shell.workspace.processing());
    let _ = update(&mut shell, Message::Workspace(Action::Discard));
    shell.selected_new_operator = Some(c.token().operator_id().clone());
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
    shell.insert_form = color;
    let new_id = operator_editor::generate_stage_id_for(
        &workspace::screen(&shell).unwrap().draft,
        c.token().operator_id().as_str(),
    );
    let new = c.with_test_context(session, 5, new_id.clone());
    assert!(shell.color_extraction.begin(new_id, 5));
    let _ = update(
        &mut shell,
        Message::ColorTargetExtracted(ExtractColorTargetResponse::Candidate(new.clone())),
    );
    assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 1);
    assert!(shell.modify_observation.is_none());
    let before = shell.insert_form.target_h_deg.clone();
    shell.insert_form.roi_x = "0.1".into();
    let _ = update(&mut shell, Message::NewColorTargetConfirmed(Ok(new)));
    assert_eq!(shell.insert_form.target_h_deg, before);
    assert!(shell.color_extraction.candidate().is_none());
    edit_channels::cleanup(shell).await;
}

#[tokio::test]
async fn cancelled_new_shape_preserves_form_and_old_replies_cannot_unlock_a_later_request() {
    let (mut shell, _sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    let session = shell.edit_session_id.unwrap();
    let c = shape_candidate(None).with_test_context(session, 4);
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
    shell.selected_new_operator = Some(c.token().operator_id().clone());
    shell.shape_form = shape_form();
    shell.shape_form.maximum_rotation_deg = "7".into();
    assert!(shell.shape_authoring.begin_new_roi(session, 4, false));
    let source = ShapeExtractionSource::NewStage {
        channel_id: main_channel(),
        search_roi: c.search_roi,
        preprocessing: c.preprocessing,
    };
    let generation = shell
        .shape_authoring
        .begin_extraction(session, 4, source.clone(), false)
        .unwrap();
    assert!(shell.shape_authoring.receive(generation, c.clone()));
    assert_eq!(update(&mut shell, Message::CancelShapeAuthoring).units(), 1);
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    assert!(shell.shape_authoring.new_stage_context().is_some());
    let old = update::candidate::Request::start(&mut shell.workspace, session);
    let _current = update::candidate::Request::start(&mut shell.workspace, session);
    let active = shell
        .shape_authoring
        .begin_extraction(session, 4, source, false)
        .unwrap();
    shell.command_in_flight = true;
    let late = Message::ShapeExtracted(generation, ExtractShapeTemplateResponse::Candidate(c));
    assert_eq!(
        update(&mut shell, Message::AuthoringReply(old, Box::new(late))).units(),
        1
    );
    assert!(shell.command_in_flight);
    assert!(shell.shape_authoring.extracting_for(None));
    let _ = update(
        &mut shell,
        Message::ShapeExtracted(active, ExtractShapeTemplateResponse::TooFewEdges),
    );
    assert!(
        shell
            .workspace
            .extraction_note
            .as_ref()
            .unwrap()
            .contains("边缘过少")
    );
    assert!(shell.shape_authoring.new_stage_context().is_some());
    edit_channels::cleanup(shell).await;
}
