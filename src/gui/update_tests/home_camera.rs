use super::*;
use crate::camera::adapter::{CameraDeviceSummary, CameraEnumerationError, CameraOpenError};
use std::path::PathBuf;

fn device(id: &str) -> CameraDeviceSummary {
    CameraDeviceSummary {
        device_id: id.into(),
        display_name: format!("Camera {id}"),
    }
}

fn enumerating_shell() -> Shell {
    Shell {
        candidate_path: Some(PathBuf::from("scheme.json")),
        command_in_flight: true,
        home_camera_state: HomeCameraState::Enumerating,
        ..Shell::default()
    }
}

#[test]
fn home_camera_initial_and_scheme_first_guards_have_no_candidates_or_commands() {
    let mut shell = Shell::default();
    assert_eq!(shell.home_camera_state, HomeCameraState::Unselected);
    assert!(shell.camera_devices.is_empty());
    assert!(shell.camera_device_id.is_none());

    assert_eq!(update(&mut shell, Message::EnumerateCameras).units(), 0);
    assert_eq!(update(&mut shell, Message::EnterEdit).units(), 0);
    assert_eq!(update(&mut shell, Message::EnterProduction).units(), 0);
    assert!(!shell.command_in_flight);
}

#[test]
fn enumeration_success_failure_refresh_retention_and_disappearance_are_local() {
    let mut shell = enumerating_shell();
    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(EnumerateCameraDevicesResponse::Devices(vec![
            device("a"),
            device("b"),
        ])),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Ready);
    assert_eq!(shell.camera_devices.len(), 2);
    assert!(
        shell.camera_device_id.is_none(),
        "initial enumeration must not auto-select"
    );

    let _ = update(&mut shell, Message::SelectCamera("b".into()));
    assert_eq!(shell.camera_device_id.as_deref(), Some("b"));
    shell.home_camera_state = HomeCameraState::Enumerating;
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(EnumerateCameraDevicesResponse::Devices(vec![
            device("b"),
            device("c"),
        ])),
    );
    assert_eq!(shell.camera_device_id.as_deref(), Some("b"));

    shell.home_camera_state = HomeCameraState::Enumerating;
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(EnumerateCameraDevicesResponse::Devices(vec![device("c")])),
    );
    assert!(shell.camera_device_id.is_none());
    assert_eq!(
        shell.notice.as_deref(),
        Some("先前选择的摄像头已消失，请重新选择")
    );

    shell.home_camera_state = HomeCameraState::Enumerating;
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(EnumerateCameraDevicesResponse::EnumerationFailed(
            CameraEnumerationError::BackendInitializationFailed,
        )),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Failed);
    assert_eq!(shell.camera_devices, vec![device("c")]);
    assert_eq!(
        shell.notice.as_deref(),
        Some("枚举摄像头失败，请刷新后重试")
    );
}

#[test]
fn opening_failure_retains_path_devices_and_selection_and_late_results_are_ignored() {
    let mut shell = Shell {
        candidate_path: Some(PathBuf::from("scheme.json")),
        camera_devices: vec![device("a")],
        camera_device_id: Some("a".into()),
        command_in_flight: true,
        home_camera_state: HomeCameraState::Opening,
        home_open_target: Some(HomeOpenTarget::Edit),
        ..Shell::default()
    };
    let _ = update(
        &mut shell,
        Message::EnteredEdit(EnterEditModeResponse::CameraOpenFailed(
            CameraOpenError::DeviceBusy,
        )),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Failed);
    assert_eq!(shell.camera_device_id.as_deref(), Some("a"));
    assert_eq!(shell.camera_devices, vec![device("a")]);
    assert_eq!(shell.candidate_path, Some(PathBuf::from("scheme.json")));
    assert!(!shell.command_in_flight);

    let _ = update(
        &mut shell,
        Message::CamerasEnumerated(EnumerateCameraDevicesResponse::Devices(vec![device(
            "late",
        )])),
    );
    assert_eq!(shell.camera_devices, vec![device("a")]);
}

#[test]
fn successful_entry_and_return_home_clear_devices_and_require_reselection() {
    let mut shell = Shell {
        candidate_path: Some(PathBuf::from("scheme.json")),
        camera_devices: vec![device("a")],
        camera_device_id: Some("a".into()),
        command_in_flight: true,
        home_camera_state: HomeCameraState::Opening,
        home_open_target: Some(HomeOpenTarget::Production),
        ..Shell::default()
    };
    let session = crate::domain::id::ModeSessionIdGenerator::new().next();
    let _ = update(
        &mut shell,
        Message::Entered(EnterProductionModeResponse::EnteredProductionMode(session)),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Connected);
    assert!(shell.camera_devices.is_empty());
    assert!(shell.camera_device_id.is_none());

    let _ = update(
        &mut shell,
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Unselected);
    assert_eq!(shell.candidate_path, Some(PathBuf::from("scheme.json")));
    assert!(shell.camera_device_id.is_none());
}

#[test]
fn duplicate_selection_and_late_mode_response_do_not_restore_cleared_state() {
    let mut shell = enumerating_shell();
    assert_eq!(update(&mut shell, Message::EnumerateCameras).units(), 0);
    let _ = update(&mut shell, Message::SelectCamera("unknown".into()));
    assert!(shell.camera_device_id.is_none());

    update::update_session::clear_home_camera(&mut shell);
    shell.command_in_flight = false;
    let session = crate::domain::id::ModeSessionIdGenerator::new().next();
    let _ = update(
        &mut shell,
        Message::EnteredEdit(EnterEditModeResponse::EnteredEditMode(session)),
    );
    assert_eq!(shell.home_camera_state, HomeCameraState::Unselected);
    assert!(shell.camera_devices.is_empty());
}

#[test]
fn four_camera_open_errors_have_distinct_actionable_chinese_text() {
    let cases = [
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
    ];
    for (error, expected) in cases {
        assert_eq!(
            texts::enter_edit_response_text(&EnterEditModeResponse::CameraOpenFailed(error)),
            expected
        );
    }
}
