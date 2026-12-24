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
