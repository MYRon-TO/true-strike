use super::*;
use crate::app_controller::{binding::CameraBinding, message::ApplyEditBindingsResponse};
use crate::scheme::{ChannelConfig, ConfigLocation, StageLocation};
use channels::Action;

fn other() -> ChannelId {
    ChannelId::new("other").unwrap()
}
fn channel(id: ChannelId) -> ChannelConfig {
    ChannelConfig {
        channel_id: id,
        display_name: "Main".into(),
        stages: vec![],
    }
}

pub(super) fn fixture() -> (Shell, watch::Sender<AppViewSnapshot>) {
    let mut port = crate::application::runtime::fake_application_port();
    let mut snapshot = port.snapshots.borrow().clone();
    let (sender, receiver) = watch::channel(snapshot.clone());
    port.snapshots = receiver;
    let mut shell = Shell::default();
    let _ = update(
        &mut shell,
        Message::Started(Arc::new(Mutex::new(Some(port)))),
    );
    let mut draft = draft_with_shape();
    draft.channels.push(channel(other()));
    snapshot.lifecycle = ApplicationLifecycle::Running;
    snapshot.screen = Screen::Edit(EditScreenSnapshot {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        config_path: "edit.json".into(),
        draft,
        latest_accepted: None,
        presentation_source: None,
        presentation: None,
    });
    sender.send_replace(snapshot);
    let _ = update(&mut shell, Message::Refresh);
    (shell, sender)
}

pub(super) async fn cleanup(shell: Shell) {
    shell.started.unwrap()._runtime.cleanup_for_test().await;
}

#[tokio::test]
async fn test_rejection_focuses_only_the_current_request_error() {
    let (mut shell, _sender) = fixture();
    let _ = update(&mut shell, Message::Channel(Action::Select(other())));
    let _ = update(
        &mut shell,
        Message::Feedback(result_views::Action::Select(
            result_views::Category::Reference,
        )),
    );
    let location = ConfigLocation::Stage {
        channel_index: 0,
        index: 0,
        location: StageLocation::DisplayName,
    };
    let reject = |key, code: &str| {
        Message::TestInspectionStarted(
            key,
            StartTestInspectionResponse::ConfigInvalid {
                location: location.clone(),
                code: code.into(),
                diagnostic: "internal".into(),
            },
        )
    };
    let mut previous = None;
    for (notice, code) in [
        (Some("草稿修改成功".to_owned()), "stage.name"),
        (None, "stage.empty"),
    ] {
        shell.notice = notice.clone();
        let _ = update(
            &mut shell,
            Message::StartTestInspection(InspectionScope::Workpiece),
        );
        let key = shell.inspection_request.as_ref().unwrap().key;
        if let Some(old) = previous {
            let _ = update(&mut shell, reject(old, "stale"));
            assert!(shell.command_in_flight);
            assert!(!shell.edit_error.as_ref().unwrap().message.contains("stale"));
        }
        let _ = update(&mut shell, reject(key, code));
        assert_eq!(shell.edit_channel, Some(other()));
        assert_eq!(shell.feedback.category, result_views::Category::Reference);
        assert!(shell.feedback.unread(result_views::Category::Issues));
        assert!(shell.feedback.unread(result_views::Category::Test));
        let error = shell.edit_error.as_ref().unwrap();
        assert_eq!(error.target, edit::error_target(&location));
        assert!(error.message.contains(code));
        assert!(!error.message.contains("internal"));
        assert!(
            shell
                .inspection_request
                .as_ref()
                .unwrap()
                .summary(None)
                .ends_with(&error.message)
        );
        assert_eq!(shell.notice, notice);
        previous = Some(key);
    }
    let _ = update(
        &mut shell,
        Message::Feedback(result_views::Action::Select(result_views::Category::Issues)),
    );
    assert!(!shell.feedback.unread(result_views::Category::Issues));
    assert!(shell.feedback.unread(result_views::Category::Test));
    let _ = result_views::feedback_view(&shell, workspace::screen(&shell).unwrap());
    let _ = update(
        &mut shell,
        Message::Validated(ValidateDraftResponse::DraftValid),
    );
    assert!(shell.edit_error.is_none());
    cleanup(shell).await;
}

#[tokio::test]
async fn local_test_only_targets_selection_but_complete_test_is_independent() {
    let (mut shell, _sender) = fixture();
    let local = Message::StartTestInspection(InspectionScope::Channel(main_channel()));
    assert_eq!(update(&mut shell, local.clone()).units(), 0);
    let _ = update(&mut shell, Message::Channel(Action::Select(main_channel())));
    assert_eq!(update(&mut shell, local.clone()).units(), 1);
    let key = shell.inspection_request.as_ref().unwrap().key;
    let _ = update(
        &mut shell,
        Message::TestInspectionStarted(key, StartTestInspectionResponse::NoFrame(main_channel())),
    );
    assert!(
        shell
            .inspection_request
            .as_ref()
            .unwrap()
            .summary(None)
            .contains("main")
    );
    let _ = update(&mut shell, Message::Channel(Action::Select(other())));
    assert_eq!(update(&mut shell, local).units(), 0);
    assert_eq!(
        update(
            &mut shell,
            Message::StartTestInspection(InspectionScope::Workpiece)
        )
        .units(),
        1
    );
    cleanup(shell).await;
}

#[tokio::test]
async fn zero_channels_remains_editable_and_only_explicit_insert_selects_a_channel() {
    let (mut shell, sender) = fixture();
    assert_eq!(shell.edit_channel, None);
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels.clear();
            screen.draft.draft_version += 1;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert!(shell.edit_form.as_ref().unwrap().stages.is_empty());
    for action in [Action::Id("other".into()), Action::Name("Main".into())] {
        let _ = update(&mut shell, Message::Channel(action));
    }
    assert_eq!(
        update(&mut shell, Message::Channel(Action::Insert)).units(),
        1
    );
    let version = shell.edit_form.as_ref().unwrap().source_version + 1;
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(version)),
    );
    assert!(shell.command_in_flight);
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels.push(channel(other()));
            screen.draft.draft_version = version;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(shell.edit_channel, Some(other()));
    assert!(shell.unsaved_changes);
    assert!(!shell.command_in_flight);
    cleanup(shell).await;
}

#[tokio::test]
async fn channel_switch_resets_authoring_but_not_the_workpiece_rule_and_errors_locate_the_source() {
    let (mut shell, _sender) = fixture();
    let _ = update(&mut shell, Message::Channel(Action::Select(main_channel())));
    assert_eq!(shell.stage_selection.selected().unwrap().as_str(), "shape");
    let _ = update(
        &mut shell,
        Message::SetDecisionRule(DecisionRuleForm::AlwaysFail),
    );
    let candidate = candidate().with_test_context(
        shell.edit_session_id.unwrap(),
        shell.edit_form.as_ref().unwrap().source_version,
        StageId::new("new_color").unwrap(),
    );
    shell.color_extraction = ColorExtractionState::Candidate(candidate.clone());
    let _ = update(&mut shell, Message::Channel(Action::Select(other())));
    assert_eq!(shell.edit_channel, Some(main_channel()));
    let _ = update(&mut shell, Message::Workspace(workspace::Action::Cancel));
    assert!(shell.color_extraction.candidate().is_some());
    let _ = update(&mut shell, Message::Channel(Action::Select(other())));
    let _ = update(&mut shell, Message::Workspace(workspace::Action::Discard));
    assert!(shell.stage_selection.selected().is_none());
    assert!(shell.shape_form_provenance.is_none());
    assert!(shell.color_extraction.candidate().is_none());
    assert_eq!(
        shell.edit_form.as_ref().unwrap().decision_rule,
        DecisionRuleForm::AlwaysFail
    );
    shell.color_extraction.begin(
        candidate.stage_id().clone(),
        candidate.token().draft_version(),
    );
    let _ = update(
        &mut shell,
        Message::ColorTargetExtracted(ExtractColorTargetResponse::Candidate(candidate)),
    );
    assert!(shell.color_extraction.candidate().is_none());
    let location = ConfigLocation::Stage {
        channel_index: 0,
        index: 0,
        location: StageLocation::DisplayName,
    };
    let _ = update(
        &mut shell,
        Message::Validated(ValidateDraftResponse::ConfigInvalid {
            location: location.clone(),
            code: "stage.name".into(),
            diagnostic: "internal".into(),
        }),
    );
    assert_eq!(shell.edit_channel, Some(main_channel()));
    assert_eq!(shell.stage_selection.selected().unwrap().as_str(), "shape");
    assert_eq!(
        shell.edit_error.as_ref().unwrap().target,
        edit::error_target(&location)
    );
    cleanup(shell).await;
}

#[tokio::test]
async fn edit_open_and_refresh_preserve_active_channels_and_reject_stale_choices() {
    let (mut shell, sender) = fixture();
    let _ = update(&mut shell, Message::Channel(Action::Select(main_channel())));
    assert_eq!(
        update(&mut shell, Message::Channel(Action::OpenRemaining)).units(),
        0
    );
    assert_eq!(
        update(&mut shell, Message::Channel(Action::Enumerate)).units(),
        1
    );
    let epoch = shell.devices.generation;
    let ids = crate::domain::id::PairingIdGenerator::new();
    let pairing_id = ids.next();
    let devices = ["a", "b"].map(|id| CameraDeviceSummary {
        device_id: id.into(),
        display_name: "Camera".into(),
    });
    let _ = update(
        &mut shell,
        Message::Channel(Action::Enumerated(
            epoch,
            BeginPairingResponse::PairingStarted {
                pairing_id,
                devices: devices.to_vec(),
            },
        )),
    );
    let _ = update(
        &mut shell,
        Message::SelectCamera(epoch, main_channel(), "b".into()),
    );
    assert_eq!(
        update(&mut shell, Message::Channel(Action::OpenRemaining)).units(),
        0
    );
    let _ = update(
        &mut shell,
        Message::SelectCamera(epoch, other(), "a".into()),
    );
    assert_eq!(shell.devices.selected.len(), 2);
    assert_eq!(
        update(&mut shell, Message::Channel(Action::OpenCurrent)).units(),
        1
    );
    let current = shell.devices.generation;
    let batch = |shell: &Shell, all| {
        let snapshot = &shell.started.as_ref().unwrap().snapshot;
        let Screen::Edit(screen) = &snapshot.screen else {
            panic!()
        };
        channels::bindings(shell, screen, &snapshot.camera_status, all).unwrap()
    };
    let assignments = |shell: &Shell, all| {
        batch(shell, all)
            .assignments
            .into_iter()
            .map(|a| (a.channel_id, a.device_id))
            .collect::<Vec<_>>()
    };
    assert!(batch(&shell, false).retained.is_empty());
    assert_eq!(
        assignments(&shell, false),
        [(main_channel(), Some("b".into())), (other(), None)]
    );
    let _ = update(
        &mut shell,
        Message::Channel(Action::Opened(
            epoch,
            pairing_id,
            ApplyEditBindingsResponse::EditBindingsApplied(vec![CameraBinding {
                channel_id: main_channel(),
                device_id: "b".into(),
            }]),
        )),
    );
    assert!(shell.command_in_flight);
    let capture_id = crate::domain::id::CaptureIdGenerator::new().next();
    sender.send_modify(|snapshot| {
        snapshot.camera_status.insert(
            main_channel(),
            crate::app_controller::snapshot::CameraSessionStatus {
                device_id: "b".into(),
                capture_id,
                actor: CameraActorProjection::Capturing,
            },
        );
    });
    let _ = update(
        &mut shell,
        Message::Channel(Action::Opened(
            current,
            pairing_id,
            ApplyEditBindingsResponse::EditBindingsApplied(vec![CameraBinding {
                channel_id: main_channel(),
                device_id: "b".into(),
            }]),
        )),
    );
    assert!(shell.devices.selected.is_empty());
    assert!(shell.devices.available.is_empty());
    assert!(shell.devices.pairing.is_none());
    assert_eq!(
        update(&mut shell, Message::Channel(Action::OpenRemaining)).units(),
        0
    );
    assert_eq!(
        update(&mut shell, Message::Channel(Action::Enumerate)).units(),
        1
    );
    let next = shell.devices.generation;
    let _ = update(
        &mut shell,
        Message::Channel(Action::Enumerated(
            next,
            BeginPairingResponse::PairingStarted {
                pairing_id: ids.next(),
                devices: devices.into(),
            },
        )),
    );
    let _ = update(
        &mut shell,
        Message::SelectCamera(current, other(), "a".into()),
    );
    assert!(shell.devices.selected.is_empty());
    assert_eq!(
        update(&mut shell, Message::Channel(Action::OpenRemaining)).units(),
        0
    );
    let _ = update(&mut shell, Message::SelectCamera(next, other(), "a".into()));
    assert_eq!(batch(&shell, true).retained, [(main_channel(), capture_id)]);
    assert_eq!(
        assignments(&shell, true),
        [
            (main_channel(), Some("b".into())),
            (other(), Some("a".into()))
        ]
    );
    assert_eq!(shell.devices.selected.len(), 1);
    assert_eq!(
        update(&mut shell, Message::Channel(Action::Enumerate)).units(),
        1
    );
    assert!(shell.devices.selected.is_empty());
    assert_eq!(
        shell.started.as_ref().unwrap().snapshot.camera_status[&main_channel()].actor,
        CameraActorProjection::Capturing
    );
    let pending = shell.devices.generation;
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels.reverse();
            screen.draft.draft_version += 1;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(shell.edit_channel, Some(main_channel()));
    let _ = update(
        &mut shell,
        Message::Channel(Action::Enumerated(
            pending,
            BeginPairingResponse::PairingStarted {
                pairing_id,
                devices: vec![CameraDeviceSummary {
                    device_id: "stale".into(),
                    display_name: "Stale".into(),
                }],
            },
        )),
    );
    assert!(shell.devices.available.is_empty());
    assert!(!shell.command_in_flight);
    cleanup(shell).await;
}

#[tokio::test]
async fn independent_inputs_survive_layout_and_both_modify_delivery_orders() {
    use layout::{Message as L, Panel::*};
    for reply_first in [false, true] {
        let (mut shell, sender) = fixture();
        for message in [
            Message::Channel(Action::Select(main_channel())),
            Message::EditName("local".into()),
            Message::Channel(Action::Rename("left".into())),
            Message::EditStageDisplayName("stage".into()),
            Message::EditShapeField(ShapeField::MaximumRotation, "bad".into()),
            Message::SetDecisionRule(DecisionRuleForm::AlwaysFail),
            Message::Workspace(workspace::Action::Live(other())),
        ] {
            let _ = update(&mut shell, message);
        }
        let local = workspace::dirty(&shell);
        assert_eq!(local.len(), 5);
        for action in [
            L::Collapse(Stages),
            L::Close(Stages),
            L::OpenOverlay(Channels),
            L::Maximize(Channels),
            L::Restore,
            L::OpenBase(Stages),
        ] {
            let _ = update(&mut shell, Message::Layout(action));
            assert_eq!(workspace::dirty(&shell), local);
        }
        assert_eq!(shell.workspace.live, Some(other()));
        assert_eq!(shell.edit_channel, Some(main_channel()));
        assert_eq!(
            update(&mut shell, Message::SubmitStageDisplayName).units(),
            1
        );
        let reply = Message::Modified(ModifyDraftResponse::DraftModified(5));
        if reply_first {
            let _ = update(&mut shell, reply.clone());
        }
        sender.send_modify(|snapshot| {
            if let Screen::Edit(screen) = &mut snapshot.screen {
                screen.draft.channels[0].stages[0].display_name = "stage".into();
                screen.draft.draft_version = 5;
            }
        });
        let _ = update(&mut shell, Message::Refresh);
        if !reply_first {
            assert!(shell.command_in_flight);
            assert_eq!(workspace::dirty(&shell), local);
            let _ = update(&mut shell, reply);
        }
        assert!(!shell.command_in_flight);
        assert_eq!(workspace::dirty(&shell).len(), 4);
        assert_eq!(shell.shape_form.maximum_rotation_deg, "bad");
        assert_eq!(shell.channel_form.rename, "left");
        let form = shell.edit_form.as_ref().unwrap();
        assert_eq!(form.name, "local");
        assert_eq!(form.decision_rule, DecisionRuleForm::AlwaysFail);
        assert!(shell.workspace.conflicts.is_empty());
        cleanup(shell).await;
    }
}

#[tokio::test]
async fn switch_waits_for_each_commit_and_review_then_exit_protects_remaining_inputs() {
    use workspace::Action as W;
    let (mut shell, sender) = fixture();
    for message in [
        Message::Channel(Action::Select(main_channel())),
        Message::Channel(Action::Rename("front".into())),
        Message::EditStageDisplayName("mark".into()),
        Message::EditName("private".into()),
        Message::Channel(Action::Select(other())),
        Message::Workspace(W::Process),
    ] {
        let _ = update(&mut shell, message);
    }
    assert_eq!(
        update(&mut shell, Message::SubmitStageDisplayName).units(),
        1
    );
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(5)),
    );
    let _ = update(&mut shell, Message::Workspace(W::Continue));
    assert_eq!(shell.edit_channel, Some(main_channel()));
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels[0].stages[0].display_name = "mark".into();
            screen.draft.draft_version = 5;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(
        update(&mut shell, Message::Channel(Action::SubmitName)).units(),
        1
    );
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftVersionConflict {
            expected: 5,
            actual: 6,
        }),
    );
    assert_eq!(shell.channel_form.rename, "front");
    assert_eq!(
        shell.edit_form.as_ref().unwrap().stages[0].display_name,
        "mark"
    );
    assert_eq!(
        update(&mut shell, Message::Channel(Action::SubmitName)).units(),
        1
    );
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels[0].display_name = "front".into();
            screen.draft.draft_version = 6;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(6)),
    );
    assert_eq!(shell.edit_channel, Some(main_channel()));
    let _ = update(&mut shell, Message::Workspace(W::Continue));
    assert_eq!(shell.edit_channel, Some(other()));
    for intent in [Message::ReturnHome, Message::WindowClose] {
        assert_eq!(update(&mut shell, intent).units(), 0);
        assert!(shell.leave_state.is_none());
        let _ = update(&mut shell, Message::Workspace(W::Cancel));
        assert_eq!(shell.edit_form.as_ref().unwrap().name, "private");
    }
    let _ = update(&mut shell, Message::WindowClose);
    let _ = update(&mut shell, Message::Workspace(W::Discard));
    assert_eq!(
        shell.leave_state,
        Some(LeaveState::Confirming(leave::LeaveIntent::Shutdown))
    );
    let _ = update(&mut shell, Message::LeaveSave);
    let _ = update(&mut shell, Message::Saved(SaveDraftResponse::ShuttingDown));
    assert!(shell.unsaved_changes && shell.leave_save_error.is_some());
    let _ = update(&mut shell, Message::LeaveCancel);
    assert_eq!(shell.shutdown, GuiShutdownState::Running);
    cleanup(shell).await;
}

#[tokio::test]
async fn deletion_is_explicit_and_scoped_and_external_conflicts_never_retarget() {
    use workspace::Action as W;
    let (mut shell, sender) = fixture();
    let delete = Message::SubmitMutation(EditRequest::RemoveChannel(main_channel()));
    for message in [
        Message::Channel(Action::Select(main_channel())),
        Message::EditStageDisplayName("local".into()),
        Message::SetDecisionRule(DecisionRuleForm::AlwaysFail),
        delete.clone(),
        Message::Workspace(W::ConfirmDelete),
        Message::Workspace(W::Cancel),
    ] {
        assert_eq!(update(&mut shell, message).units(), 0);
    }
    assert_eq!(
        shell.edit_form.as_ref().unwrap().stages[0].display_name,
        "local"
    );
    let _ = update(&mut shell, delete);
    let _ = update(&mut shell, Message::Workspace(W::ConfirmDelete));
    assert_eq!(
        update(&mut shell, Message::Workspace(W::Discard)).units(),
        1
    );
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.channels.remove(0);
            screen.draft.draft_version = 5;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(shell.edit_channel, Some(main_channel()));
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(5)),
    );
    assert_eq!(shell.edit_channel, None);
    assert_eq!(
        shell.edit_form.as_ref().unwrap().decision_rule,
        DecisionRuleForm::AlwaysFail
    );
    let _ = update(&mut shell, Message::EditName("local".into()));
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.name = "external".into();
            screen.draft.draft_version = 6;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(shell.edit_form.as_ref().unwrap().name, "local");
    assert_eq!(update(&mut shell, Message::SubmitName).units(), 0);
    let _ = update(&mut shell, Message::Workspace(W::ResetConflicts));
    assert_eq!(shell.edit_form.as_ref().unwrap().name, "external");
    assert_eq!(workspace::dirty(&shell), vec![workspace::Unit::Decision]);
    cleanup(shell).await;
}

#[tokio::test]
async fn new_stage_input_survives_unrelated_submit_and_late_reply_cannot_cross_sessions() {
    use workspace::Action as W;
    let (mut shell, sender) = fixture();
    let session = shell.edit_session_id.unwrap();
    let _ = update(&mut shell, Message::Channel(Action::Select(main_channel())));
    let _ = update(&mut shell, Message::Workspace(W::NewStage));
    // The empty test catalog has no editor; mount the existing colour form.
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::RoiX, "0.23".into()),
    );
    let _ = update(&mut shell, Message::EditName("renamed".into()));
    assert_eq!(update(&mut shell, Message::SubmitName).units(), 1);
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.draft.name = "renamed".into();
            screen.draft.draft_version = 5;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(5)),
    );
    assert_eq!(workspace::dirty(&shell), vec![workspace::Unit::NewStage]);
    let _ = update(
        &mut shell,
        Message::SelectStage(StageId::new("shape").unwrap()),
    );
    let _ = update(&mut shell, Message::Workspace(W::Cancel));
    assert_eq!(shell.insert_form.roi_x, "0.23");
    let _ = update(&mut shell, Message::EditName("second".into()));
    assert_eq!(update(&mut shell, Message::SubmitName).units(), 1);
    let sessions = ModeSessionIdGenerator::new();
    let other_session = std::iter::from_fn(|| Some(sessions.next()))
        .find(|s| *s != session)
        .unwrap();
    sender.send_modify(|snapshot| {
        if let Screen::Edit(screen) = &mut snapshot.screen {
            screen.mode_session_id = other_session;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    assert!(workspace::dirty(&shell).is_empty());
    assert!(!shell.unsaved_changes);
    let _ = update(&mut shell, Message::EditName("new session".into()));
    assert_eq!(update(&mut shell, Message::SubmitName).units(), 1);
    let _ = update(
        &mut shell,
        Message::EditReply(
            session,
            Box::new(Message::Modified(ModifyDraftResponse::ShuttingDown)),
        ),
    );
    assert!(shell.command_in_flight && shell.modify_observation.is_some());
    assert_eq!(shell.edit_form.as_ref().unwrap().name, "new session");
    cleanup(shell).await;
}

#[tokio::test]
async fn toast_and_switch_confirmation_preserve_details_input_focus() {
    use iced::advanced::{
        text,
        widget::{Tree, tree::Tag},
    };
    type Input = iced::widget::text_input::State<<iced::Renderer as text::Renderer>::Paragraph>;
    fn input(tree: &mut Tree) -> Option<&mut Input> {
        if tree.tag == Tag::of::<Input>() {
            return Some(tree.state.downcast_mut());
        }
        tree.children.iter_mut().find_map(input)
    }

    let (mut shell, _sender) = fixture();
    let _ = update(
        &mut shell,
        Message::Workspace(workspace::Action::Details(true)),
    );
    let _ = update(&mut shell, Message::EditName("local".into()));
    let mut tree = Tree::new(view(&shell));
    input(&mut tree).unwrap().focus();
    for notice in [Some("saved".to_owned()), None] {
        shell.notice = notice;
        tree.diff(view(&shell));
        assert!(input(&mut tree).unwrap().is_focused());
    }
    for (message, confirming) in [
        (Message::ReturnHome, true),
        (Message::Workspace(workspace::Action::Cancel), false),
    ] {
        let _ = update(&mut shell, message);
        assert_eq!(shell.workspace.processing(), confirming);
        tree.diff(view(&shell));
        assert!(input(&mut tree).unwrap().is_focused());
    }
    cleanup(shell).await;
}
