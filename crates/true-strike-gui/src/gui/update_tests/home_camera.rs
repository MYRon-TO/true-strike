use super::*;
use crate::app_controller::message::{CameraUnavailable, CameraUnavailableReason};
use crate::camera::adapter::{CameraEnumerationError, CameraOpenError};
use pairing::{Action as Pair, End, Reply};

fn device(id: &str) -> CameraDeviceSummary {
    CameraDeviceSummary {
        device_id: id.into(),
        display_name: "同名相机".into(),
    }
}

fn home(request: HomeRequest) -> Shell {
    Shell {
        candidate_path: Some("scheme.json".into()),
        home_channels: ["right", "left"]
            .map(|id| ChannelSummary {
                channel_id: ChannelId::new(id).unwrap(),
                display_name: "同名通道".into(),
            })
            .into(),
        home_request: Some(request),
        command_in_flight: true,
        ..Shell::default()
    }
}

#[test]
fn home_camera_initial_and_scheme_first_guards_have_no_candidates_or_commands() {
    let mut shell = Shell::default();
    assert!(shell.devices.available.is_empty());
    assert!(shell.devices.selected.is_empty());
    for message in [
        Message::ListChannels,
        Message::EnterEdit,
        Message::EnterProduction,
    ] {
        assert_eq!(update(&mut shell, message).units(), 0);
    }
    assert!(!shell.command_in_flight);
}

#[tokio::test]
async fn production_queries_before_pairing_and_refresh_requires_manual_selection() {
    let mut shell = home(HomeRequest::Channels);
    let mut port = crate::application::runtime::fake_application_port();
    let mut snapshot = port.snapshots.borrow().clone();
    snapshot.screen = Screen::Home;
    snapshot.lifecycle = ApplicationLifecycle::Running;
    let (sender, receiver) = watch::channel(snapshot);
    port.snapshots = receiver;
    let _ = update(
        &mut shell,
        Message::Started(Arc::new(Mutex::new(Some(port)))),
    );
    let channels = std::mem::take(&mut shell.home_channels);
    assert_eq!(
        update(
            &mut shell,
            Message::ChannelsListed(
                0,
                ListSchemeChannelsResponse::SchemeChannels(channels.clone())
            )
        )
        .units(),
        1
    );
    let generation = shell.devices.generation;
    let pairing_id = crate::domain::id::PairingIdGenerator::new().next();
    let started = Reply::Began(BeginPairingResponse::PairingStarted {
        pairing_id,
        devices: vec![device("a"), device("b")],
    });
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(generation, started.clone())),
    );
    assert!(shell.devices.selected.is_empty());
    let left = End::Channel(ChannelId::new("left").unwrap());
    let right = End::Channel(ChannelId::new("right").unwrap());
    let a = End::Device("a".into());
    let b = End::Device("b".into());
    for (end, expected) in [
        (&left, "选择通道"),
        (&left, "取消选择"),
        (&a, "选择设备"),
        (&left, "分配到此通道"),
        (&right, "选择通道"),
        (&b, "分配此设备"),
    ] {
        let (label, action) = shell.devices.assignment_action(end);
        assert_eq!(label, expected);
        let _ = update(&mut shell, Message::Pair(action));
    }
    assert_eq!(shell.devices.assignment_action(&b).0, "撤销分配");
    let _ = update(&mut shell, Message::Pair(Pair::Choose(b)));
    let (label, swap) = shell.devices.assignment_action(&left);
    assert_eq!(label, "互换");
    let _ = update(&mut shell, Message::Pair(swap));
    let bindings = shell.devices.bindings(&shell.home_channels).unwrap();
    assert_eq!(bindings[0].device_id.as_deref(), Some("a"));
    assert_eq!(bindings[1].device_id.as_deref(), Some("b"));
    // Preview claims are independent of assignments, even when the watch arrives first.
    use crate::app_controller::{
        message::{StartDevicePreviewResponse, StopDevicePreviewResponse},
        snapshot::{PairingStatus, PreviewStatus},
    };
    let capture_id = crate::domain::id::CaptureIdGenerator::new().next();
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::Preview("b".into(), true))).units(),
        1
    );
    sender.send_modify(|s| {
        s.pairing_status = Some(PairingStatus {
            pairing_id,
            previews: [(
                "b".into(),
                PreviewStatus {
                    capture_id,
                    actor: CameraActorProjection::Capturing,
                },
            )]
            .into(),
        })
    });
    let _ = update(&mut shell, Message::Refresh);
    assert!(shell.command_in_flight);
    let epoch = shell.devices.generation;
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(
            epoch,
            Reply::Started(
                "b".into(),
                StartDevicePreviewResponse::PreviewStarted(capture_id),
            ),
        )),
    );
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::Preview("b".into(), false))).units(),
        1
    );
    sender.send_modify(|s| s.pairing_status.as_mut().unwrap().previews.clear());
    let epoch = shell.devices.generation;
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(
            epoch,
            Reply::Stopped("b".into(), StopDevicePreviewResponse::PreviewStopped),
        )),
    );
    assert_eq!(
        shell.devices.bindings(&shell.home_channels).unwrap(),
        bindings
    );
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Clear(ChannelId::new("left").unwrap())),
    );
    let _ = update(&mut shell, Message::Pair(Pair::Choose(a)));
    let (label, move_device) = shell.devices.assignment_action(&left);
    assert_eq!(label, "分配到此通道");
    let _ = update(&mut shell, Message::Pair(move_device));
    assert_eq!(
        shell.devices.selected[&ChannelId::new("left").unwrap()],
        "a"
    );
    assert_eq!(update(&mut shell, Message::EnterProduction).units(), 0);
    assert!(!shell.command_in_flight);
    assert_eq!(
        update(&mut shell, Message::Pair(Pair::Refresh(true))).units(),
        0
    );
    assert_eq!(shell.devices.selected.len(), 1);
    assert_eq!(update(&mut shell, Message::Pair(Pair::Restart)).units(), 1);
    let epoch = shell.devices.generation;
    assert_eq!(
        update(
            &mut shell,
            Message::Pair(Pair::Reply(
                epoch,
                Reply::Cancelled(
                    Some(Box::new(Message::ListChannels)),
                    CancelPairingResponse::PairingCancelled
                )
            ))
        )
        .units(),
        1
    );
    assert!(shell.devices.pairing.is_none());
    assert!(shell.devices.selected.is_empty());
    let _ = update(&mut shell, Message::Pair(Pair::Reply(generation, started)));
    assert!(shell.command_in_flight);
    assert!(shell.devices.available.is_empty());
    let epoch = shell.devices.generation;
    let _ = update(
        &mut shell,
        Message::ChannelsListed(epoch, ListSchemeChannelsResponse::SchemeChannels(channels)),
    );
    let epoch = shell.devices.generation;
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(
            epoch,
            Reply::Began(BeginPairingResponse::EnumerationFailed(
                CameraEnumerationError::BackendInitializationFailed,
            )),
        )),
    );
    assert!(shell.notice.unwrap().contains("枚举摄像头失败"));
    shell
        .started
        .take()
        .unwrap()
        ._runtime
        .cleanup_for_test()
        .await;
}

fn unavailable(error: CameraOpenError) -> EnterProductionModeResponse {
    EnterProductionModeResponse::CameraUnavailable(CameraUnavailable {
        channel_id: ChannelId::new("left").unwrap(),
        reason: CameraUnavailableReason::OpenFailed(error),
    })
}

#[test]
fn opening_failure_retains_path_devices_and_selection_and_late_results_are_ignored() {
    let mut shell = home(HomeRequest::Production);
    shell.devices.available.push(device("a"));
    shell
        .devices
        .selected
        .insert(ChannelId::new("left").unwrap(), "a".into());
    let _ = update(
        &mut shell,
        Message::Entered(0, unavailable(CameraOpenError::DeviceBusy)),
    );
    assert!(shell.notice.as_deref().unwrap().contains("left"));
    assert!(!shell.command_in_flight);
    let _ = update(
        &mut shell,
        Message::Pair(Pair::Reply(
            0,
            Reply::Began(BeginPairingResponse::PairingStarted {
                pairing_id: crate::domain::id::PairingIdGenerator::new().next(),
                devices: vec![device("late")],
            }),
        )),
    );
    assert_eq!(shell.devices.available, vec![device("a")]);
    assert_eq!(shell.devices.selected.len(), 1);
    assert_eq!(shell.candidate_path, Some("scheme.json".into()));
}

#[test]
fn changed_production_channels_require_a_new_query_but_duplicate_devices_can_be_corrected() {
    use crate::app_controller::binding::{BindingInvalid, BindingInvalidReason::*};
    for reason in [MissingChannel, UnknownChannel, DuplicateDevice] {
        let mut shell = home(HomeRequest::Production);
        let channel_id = ChannelId::new("left").unwrap();
        shell.devices.available.push(device("a"));
        shell
            .devices
            .selected
            .insert(channel_id.clone(), "a".into());
        let response =
            EnterProductionModeResponse::BindingInvalid(BindingInvalid { channel_id, reason });
        assert_eq!(update(&mut shell, Message::Entered(0, response)).units(), 0);
        let stale = reason != DuplicateDevice;
        assert_eq!(shell.home_channels.len(), 2);
        assert_eq!(shell.devices.changed_scheme, stale);
        assert_eq!(shell.devices.selected.len(), 1);
        assert_eq!(shell.notice.unwrap().contains("重新查询生产通道"), stale);
        assert_eq!(shell.candidate_path, Some("scheme.json".into()));
        assert!(!shell.command_in_flight);
    }
}

#[test]
fn successful_entry_and_return_home_clear_devices_and_require_reselection() {
    let mut shell = home(HomeRequest::Production);
    shell.devices.available.push(device("a"));
    shell
        .devices
        .selected
        .insert(ChannelId::new("left").unwrap(), "a".into());
    let session = crate::domain::id::ModeSessionIdGenerator::new().next();
    let _ = update(
        &mut shell,
        Message::Entered(
            0,
            EnterProductionModeResponse::EnteredProductionMode(session),
        ),
    );
    assert!(shell.devices.selected.is_empty());
    assert!(shell.devices.available.is_empty());
    let _ = update(
        &mut shell,
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome),
    );
    assert_eq!(shell.candidate_path, Some("scheme.json".into()));
    assert!(shell.devices.bindings(&shell.home_channels).is_none());
}

#[test]
fn duplicate_selection_and_late_mode_response_do_not_restore_cleared_state() {
    let mut shell = home(HomeRequest::Channels);
    let old = shell.home_channels.clone();
    shell.dialog_open = true;
    let _ = update(&mut shell, Message::FileChosen(Some("new.json".into())));
    shell.home_request = Some(HomeRequest::Channels);
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::ChannelsListed(0, ListSchemeChannelsResponse::SchemeChannels(old)),
    );
    let _ = update(
        &mut shell,
        Message::Entered(0, unavailable(CameraOpenError::DeviceBusy)),
    );
    assert!(shell.home_channels.is_empty());
    assert!(shell.command_in_flight);
    assert!(shell.notice.is_none());
}

#[test]
fn four_camera_open_errors_have_distinct_actionable_chinese_text() {
    for (error, text) in [
        (CameraOpenError::DeviceNotFound, "未找到所选摄像头"),
        (CameraOpenError::DeviceBusy, "所选摄像头正被占用"),
        (
            CameraOpenError::UnsupportedMode,
            "所选摄像头不支持所需采集模式",
        ),
        (
            CameraOpenError::BackendInitializationFailed,
            "摄像头后端初始化失败",
        ),
    ] {
        assert_eq!(
            texts::enter_response_text(&unavailable(error)),
            format!("通道 left：{text}")
        );
    }
}
