use super::*;
use crate::app_controller::message::{CameraUnavailable, CameraUnavailableReason};
use crate::camera::adapter::{CameraEnumerationError, CameraOpenError};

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
        Message::EnumerateCameras,
        Message::EnterEdit,
        Message::EnterProduction,
    ] {
        assert_eq!(update(&mut shell, message).units(), 0);
    }
    assert!(!shell.command_in_flight);
}

#[tokio::test]
async fn enumeration_success_failure_and_refresh_require_fresh_manual_selections() {
    let mut shell = home(HomeRequest::Enumerate);
    let mut port = crate::application::runtime::fake_application_port();
    let mut snapshot = port.snapshots.borrow().clone();
    snapshot.screen = Screen::Home;
    snapshot.lifecycle = ApplicationLifecycle::Running;
    let (_sender, receiver) = watch::channel(snapshot);
    port.snapshots = receiver;
    let _ = update(
        &mut shell,
        Message::Started(Arc::new(Mutex::new(Some(port)))),
    );
    let pairing_id = crate::domain::id::PairingIdGenerator::new().next();
    let devices = BeginPairingResponse::PairingStarted {
        pairing_id,
        devices: vec![device("a"), device("b")],
    };
    let _ = update(&mut shell, Message::CamerasEnumerated(0, devices.clone()));
    assert!(shell.devices.selected.is_empty());
    assert_ne!(
        views::DeviceOption(device("a")).to_string(),
        views::DeviceOption(device("b")).to_string()
    );
    for (id, value) in [("left", "b"), ("right", "a")] {
        let _ = update(
            &mut shell,
            Message::SelectCamera(0, ChannelId::new(id).unwrap(), value.into()),
        );
    }
    let bindings = shell.devices.bindings(&shell.home_channels).unwrap();
    assert_eq!(bindings[0].channel_id.as_str(), "right");
    assert_eq!(bindings[0].device_id.as_deref(), Some("a"));
    assert_eq!(bindings[1].device_id.as_deref(), Some("b"));
    assert_eq!(update(&mut shell, Message::EnumerateCameras).units(), 1);
    assert!(shell.devices.pairing.is_some());
    assert_eq!(
        update(
            &mut shell,
            Message::PairingCancelled(
                pairing_id,
                Box::new(Message::EnumerateCameras),
                CancelPairingResponse::PairingCancelled
            )
        )
        .units(),
        1
    );
    assert!(shell.devices.pairing.is_none());
    assert!(shell.devices.selected.is_empty());
    let generation = shell.devices.generation;
    let _ = update(&mut shell, Message::CamerasEnumerated(0, devices));
    assert!(shell.command_in_flight);
    assert!(shell.devices.available.is_empty());
    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(
            generation,
            BeginPairingResponse::EnumerationFailed(
                CameraEnumerationError::BackendInitializationFailed,
            ),
        ),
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
        Message::CamerasEnumerated(
            0,
            BeginPairingResponse::PairingStarted {
                pairing_id: crate::domain::id::PairingIdGenerator::new().next(),
                devices: vec![device("late")],
            },
        ),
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
        assert_eq!(shell.home_channels.is_empty(), stale);
        assert_eq!(shell.devices.available.is_empty(), stale);
        assert_eq!(shell.devices.selected.is_empty(), stale);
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
