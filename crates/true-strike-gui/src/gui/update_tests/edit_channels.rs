use super::*;
use crate::app_controller::message::ApplyEditBindingsResponse;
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
async fn edit_pairing_preserves_input_and_requires_reselection_after_interruption() {
    use pairing::{Action as Pair, End, Reply};
    let (mut shell, sender) = fixture();
    let captures = crate::domain::id::CaptureIdGenerator::new();
    let capture_id = captures.next();
    let stopped = CameraActorProjection::Stopped(
        crate::camera::message::CameraStopReason::CaptureInterrupted,
    );
    sender.send_modify(|snapshot| {
        snapshot.camera_status.insert(
            other(),
            crate::app_controller::snapshot::CameraSessionStatus {
                device_id: "b".into(),
                capture_id: captures.next(),
                actor: stopped,
            },
        );
        snapshot.camera_status.insert(
            main_channel(),
            crate::app_controller::snapshot::CameraSessionStatus {
                device_id: "a".into(),
                capture_id,
                actor: CameraActorProjection::Capturing,
            },
        );
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(&mut shell, Message::Channel(Action::Select(main_channel())));
    let _ = update(&mut shell, Message::Channel(Action::Rename("local".into())));
    shell.dialog_open = true;
    assert!(pairing::edit_source(&shell).is_none());
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::BeginEdit)).units(),
        0
    );
    shell.dialog_open = false;
    assert!(pairing::edit_source(&shell).is_some());
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::BeginEdit)).units(),
        1
    );
    let epoch = shell.devices.generation;
    assert!(pairing::edit_source(&shell).is_none());
    let pairing_id = crate::domain::id::PairingIdGenerator::new().next();
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(
            epoch,
            Reply::Began(BeginPairingResponse::PairingStarted {
                pairing_id,
                devices: vec![CameraDeviceSummary {
                    device_id: "a".into(),
                    display_name: "camera".into(),
                }],
            }),
        )),
    );
    assert_eq!(shell.devices.selected[&main_channel()], "a");
    assert!(pairing::edit_source(&shell).is_none());
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::BeginEdit)).units(),
        0
    );
    assert_eq!(shell.devices.pairing, Some(pairing_id));
    let (assignments, retained) = shell
        .devices
        .edit_bindings(workspace::screen(&shell).unwrap());
    assert_eq!(retained, [(main_channel(), capture_id)]);
    assert_eq!(assignments[1].device_id, None);
    assert_eq!(
        shell.devices.assignment_action(&End::Channel(other())).0,
        "选择通道"
    );
    assert!(texts::camera_status_text(Some(stopped)).contains("采集中断"));
    for action in [Action::Id("third".into()), Action::Name("Main".into())] {
        let _ = update(&mut shell, Message::Channel(action));
    }
    assert_eq!(
        update(&mut shell, Message::Channel(Action::Insert)).units(),
        1
    );
    let version = shell.edit_form.as_ref().unwrap().source_version + 1;
    sender.send_modify(|snapshot| {
        if let Screen::Edit(edit) = &mut snapshot.screen {
            edit.draft
                .channels
                .push(channel(ChannelId::new("third").unwrap()));
            edit.draft.draft_version = version;
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(version)),
    );
    assert_eq!(shell.edit_channel, Some(main_channel()));
    assert_eq!(shell.channel_form.rename, "local");
    sender.send_modify(|snapshot| snapshot.camera_status.clear());
    let _ = update(&mut shell, Message::Refresh);
    assert_eq!(update(&mut shell, Message::Pair(Pair::Apply)).units(), 0);
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Choose(End::Device("a".into()))),
    );
    let (label, reselect) = shell
        .devices
        .assignment_action(&End::Channel(main_channel()));
    assert_eq!(label, "重新分配");
    let _ = update(&mut shell, Message::Pair(reselect));
    assert_eq!(update(&mut shell, Message::Pair(Pair::Apply)).units(), 1);
    let (assignments, retained) = shell
        .devices
        .edit_bindings(workspace::screen(&shell).unwrap());
    assert!(retained.is_empty());
    assert_eq!(assignments.len(), 3);
    let reply = Reply::Applied(ApplyEditBindingsResponse::EditBindingsApplied(vec![
        crate::app_controller::binding::CameraBinding {
            channel_id: main_channel(),
            device_id: "a".into(),
        },
    ]));
    let _ = update(&mut shell, Message::Pair(Pair::Reply(epoch, reply.clone())));
    assert!(shell.command_in_flight);
    let current = shell.devices.generation;
    let _ = update(&mut shell, Message::Pair(Pair::Reply(current, reply)));
    assert!(shell.devices.pairing.is_none());
    assert!(shell.devices.selected.is_empty());
    assert_eq!(shell.channel_form.rename, "local");
    cleanup(shell).await;
}

#[tokio::test]
async fn swap_cancel_reenter_and_retry_do_not_commit_partial_bindings() {
    use crate::app_controller::{
        message::{CameraUnavailable, CameraUnavailableReason},
        snapshot::CameraSessionStatus,
    };
    use pairing::{Action as Pair, End, Reply};
    let (mut shell, sender) = fixture();
    let ids = crate::domain::id::PairingIdGenerator::new();
    let captures = crate::domain::id::CaptureIdGenerator::new();
    sender.send_modify(|s| {
        for (channel, device) in [(main_channel(), "a"), (other(), "b")] {
            s.camera_status.insert(
                channel,
                CameraSessionStatus {
                    device_id: device.into(),
                    capture_id: captures.next(),
                    actor: CameraActorProjection::Capturing,
                },
            );
        }
    });
    let _ = update(&mut shell, Message::Refresh);
    let reply = |shell: &mut Shell, response| {
        let generation = shell.devices.generation;
        let _ = update(shell, Message::Pair(Pair::Reply(generation, response)));
    };
    for cancel in [true, false] {
        let pairing_id = ids.next();
        assert_eq!(
            update(&mut shell, Message::Pair(Pair::BeginEdit)).units(),
            1
        );
        reply(
            &mut shell,
            Reply::Began(BeginPairingResponse::PairingStarted {
                pairing_id,
                devices: vec![],
            }),
        );
        assert_eq!(shell.devices.selected[&main_channel()], "a");
        for end in [End::Channel(main_channel()), End::Device("b".into())] {
            let _ = update(&mut shell, Message::Pair(Pair::Choose(end)));
        }
        let (assignments, retained) = shell
            .devices
            .edit_bindings(workspace::screen(&shell).unwrap());
        assert!(retained.is_empty());
        assert_eq!(assignments[0].device_id.as_deref(), Some("b"));
        assert_eq!(assignments[1].device_id.as_deref(), Some("a"));
        if cancel {
            assert_eq!(update(&mut shell, Message::Pair(Pair::Cancel)).units(), 1);
            reply(
                &mut shell,
                Reply::Cancelled(None, CancelPairingResponse::PairingCancelled),
            );
            assert!(shell.devices.selected.is_empty());
        } else {
            let reason = CameraUnavailableReason::OpenFailed(
                crate::camera::adapter::CameraOpenError::DeviceBusy,
            );
            assert_eq!(
                update(&mut shell, Message::Pair(Pair::Preview("a".into(), true))).units(),
                1
            );
            reply(&mut shell, Reply::Started("a".into(), crate::app_controller::message::StartDevicePreviewResponse::PreviewUnavailable { device_id: "a".into(), reason }));
            assert_eq!(update(&mut shell, Message::Pair(Pair::Apply)).units(), 1);
            reply(
                &mut shell,
                Reply::Applied(ApplyEditBindingsResponse::CameraUnavailable(
                    CameraUnavailable {
                        channel_id: other(),
                        reason,
                    },
                )),
            );
            assert_eq!(shell.devices.selected[&main_channel()], "b");
            assert_eq!(shell.devices.pairing, Some(pairing_id));
            assert_eq!(shell.devices.failed_channel, Some(other()));
            assert!(shell.notice.is_some());
            for end in [End::Device("a".into()), End::Channel(main_channel())] {
                let _ = update(&mut shell, Message::Pair(Pair::Choose(end)));
            }
            assert!(shell.devices.error.is_none() && shell.notice.is_none());
            assert!(shell.devices.preview_error("a").is_some());
            assert_eq!(update(&mut shell, Message::Pair(Pair::Apply)).units(), 1);
            reply(
                &mut shell,
                Reply::Applied(ApplyEditBindingsResponse::CameraUnavailable(
                    CameraUnavailable {
                        channel_id: main_channel(),
                        reason,
                    },
                )),
            );
            let _ = update(&mut shell, Message::Pair(Pair::Clear(main_channel())));
            assert!(shell.devices.error.is_none() && shell.notice.is_none());
            assert!(shell.devices.preview_error("a").is_some());
            assert_eq!(
                shell
                    .devices
                    .assignment_action(&End::Channel(main_channel()))
                    .0,
                "选择通道"
            );
        }
        assert_eq!(
            shell.started.as_ref().unwrap().snapshot.camera_status[&main_channel()].device_id,
            "a"
        );
    }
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
            L::Peek(Stages, iced::Point::ORIGIN, iced::Size::new(640., 480.)),
            L::Dismiss,
            L::Close(Stages),
            L::OpenBase(Channels),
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
    assert!(!operator_editor::editor_locked(&shell));
    assert!(shell.workspace.processing());
    assert!(pairing::edit_source(&shell).is_none());
    assert_eq!(
        update(&mut shell, Message::Pair(pairing::Action::BeginEdit)).units(),
        0
    );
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
    assert!(pairing::edit_source(&shell).is_some());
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
    use iced::advanced::widget::Tree;

    let (mut shell, _sender) = fixture();
    let _ = update(
        &mut shell,
        Message::Workspace(workspace::Action::Details(true)),
    );
    let _ = update(&mut shell, Message::EditName("local".into()));
    let mut tree = Tree::new(view(&shell));
    first_input(&mut tree).unwrap().focus();
    for notice in [Some("saved".to_owned()), None] {
        shell.notice = notice;
        tree.diff(view(&shell));
        assert!(first_input(&mut tree).unwrap().is_focused());
    }
    for (message, confirming) in [
        (Message::ReturnHome, true),
        (Message::Workspace(workspace::Action::Cancel), false),
    ] {
        let _ = update(&mut shell, message);
        assert_eq!(shell.workspace.processing(), confirming);
        tree.diff(view(&shell));
        assert!(first_input(&mut tree).unwrap().is_focused());
    }
    cleanup(shell).await;
}
