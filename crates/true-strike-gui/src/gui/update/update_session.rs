use super::*;

pub(crate) async fn launch_application(
    launcher: Arc<dyn ApplicationLauncher>,
) -> Arc<Mutex<Option<ApplicationPort>>> {
    Arc::new(Mutex::new(Some(launcher.launch().await)))
}

fn desktop_directory() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join("Desktop"))
}

fn blank_config_bytes(path: &std::path::Path) -> Vec<u8> {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy())
        .unwrap_or_default();
    let name: String = stem
        .trim()
        .chars()
        .map(|character| {
            if character.is_control() {
                '_'
            } else {
                character
            }
        })
        .take(128)
        .collect();
    let name = if name.is_empty() {
        "新建方案"
    } else {
        &name
    };
    let name = serde_json::to_string(name).expect("configuration name is serializable");
    format!(
        "{{\n  \"format_version\": 2,\n  \"scheme_id\": \"new_scheme\",\n  \"revision\": 1,\n  \"name\": {name},\n  \"stages\": [],\n  \"decision_rule\": {{\n    \"kind\": \"always_pass\"\n  }}\n}}\n"
    )
    .into_bytes()
}

fn create_blank_config(path: &std::path::Path) -> Result<(), String> {
    std::fs::write(path, blank_config_bytes(path))
        .map_err(|error| format!("新建配置文件失败：{error}"))
}

pub(super) fn update_session(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::Start => {
            let launcher = Arc::clone(&shell.launcher);
            Task::perform(launch_application(launcher), Message::Started)
        }
        Message::Started(started) => {
            let started = started
                .lock()
                .expect("startup result mutex poisoned")
                .take()
                .expect("startup result delivered more than once");
            let snapshot = started.snapshots.borrow().clone();
            shell.stage_selection.reconcile(&snapshot.screen);
            shell.started = Some(GuiRuntime {
                client: started.client,
                snapshots: started.snapshots,
                latest_frame: started.latest_frame,
                _editor_catalog: started.editor_catalog,
                snapshot,
                _runtime: started.runtime,
            });
            if shell.shutdown == GuiShutdownState::Waiting {
                shutdown::attach(shell)
            } else {
                Task::none()
            }
        }
        Message::Refresh => refresh::latest_values(shell),
        Message::Exit | Message::WindowClose => leave::request(shell, leave::LeaveIntent::Shutdown),
        Message::ShutdownFinished(_) => {
            shell.shutdown = GuiShutdownState::Completed;
            iced::exit()
        }
        Message::ChooseFile if !shell.dialog_open => {
            shell.dialog_open = true;
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON 方案文件", &["json"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                },
                Message::FileChosen,
            )
        }
        Message::ChooseFile => Task::none(),
        Message::FileChosen(path) => {
            shell.dialog_open = false;
            if let Some(path) = path {
                shell.candidate_path = Some(path);
                clear_home_camera(shell);
                shell.notice = None;
            }
            Task::none()
        }
        Message::CreateFile if !shell.dialog_open => {
            shell.dialog_open = true;
            Task::perform(
                async {
                    let mut dialog = rfd::AsyncFileDialog::new()
                        .add_filter("JSON 方案文件", &["json"])
                        .set_file_name("新建方案.json");
                    if let Some(desktop) = desktop_directory() {
                        dialog = dialog.set_directory(desktop);
                    }
                    let file = dialog.save_file().await?;
                    let path = file.path().to_path_buf();
                    Some(create_blank_config(&path).map(|()| path))
                },
                Message::FileCreated,
            )
        }
        Message::CreateFile => Task::none(),
        Message::FileCreated(result) => {
            shell.dialog_open = false;
            match result {
                Some(Ok(path)) => {
                    shell.candidate_path = Some(path);
                    clear_home_camera(shell);
                    shell.notice = Some("已新建并选择空白配置".into());
                }
                Some(Err(error)) => shell.notice = Some(error),
                None => {}
            }
            Task::none()
        }
        Message::EnumerateCameras => {
            if shell.candidate_path.is_none()
                || shell.command_in_flight
                || !matches!(
                    shell.home_camera_state,
                    HomeCameraState::Unselected | HomeCameraState::Ready | HomeCameraState::Failed
                )
            {
                return Task::none();
            }
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            shell.home_camera_state = HomeCameraState::Enumerating;
            shell.notice = None;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enumerate_camera_devices().await },
                Message::CamerasEnumerated,
            )
        }
        Message::CamerasEnumerated(response) => {
            if !matches!(shell.home_camera_state, HomeCameraState::Enumerating) {
                return Task::none();
            }
            shell.command_in_flight = false;
            match response {
                EnumerateCameraDevicesResponse::Devices(devices) => {
                    let selected_disappeared =
                        shell.camera_device_id.as_ref().is_some_and(|selected| {
                            !devices.iter().any(|device| &device.device_id == selected)
                        });
                    shell.camera_devices = devices;
                    if selected_disappeared {
                        shell.camera_device_id = None;
                        shell.notice = Some("先前选择的摄像头已消失，请重新选择".into());
                    } else {
                        shell.notice = None;
                    }
                    shell.home_camera_state = HomeCameraState::Ready;
                }
                EnumerateCameraDevicesResponse::EnumerationFailed(_) => {
                    shell.home_camera_state = HomeCameraState::Failed;
                    shell.notice = Some("枚举摄像头失败，请刷新后重试".into());
                }
                EnumerateCameraDevicesResponse::ShuttingDown
                | EnumerateCameraDevicesResponse::InvalidMode(_) => {
                    clear_home_camera(shell);
                }
            }
            Task::none()
        }
        Message::SelectCamera(device_id) => {
            if !shell.command_in_flight
                && matches!(
                    shell.home_camera_state,
                    HomeCameraState::Ready | HomeCameraState::Failed
                )
                && shell
                    .camera_devices
                    .iter()
                    .any(|device| device.device_id == device_id)
            {
                shell.camera_device_id = Some(device_id);
                shell.home_camera_state = HomeCameraState::Ready;
                shell.notice = None;
            }
            Task::none()
        }
        Message::EnterEdit => {
            let (Some(runtime), Some(path)) =
                (shell.started.as_ref(), shell.candidate_path.clone())
            else {
                return Task::none();
            };
            let Some(camera_device_id) = shell.camera_device_id.clone() else {
                shell.notice = Some("请先选择摄像头".into());
                return Task::none();
            };
            shell.command_in_flight = true;
            shell.home_camera_state = HomeCameraState::Opening;
            shell.home_open_target = Some(HomeOpenTarget::Edit);
            shell.notice = None;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_edit_mode(path, camera_device_id).await },
                Message::EnteredEdit,
            )
        }
        Message::EnteredEdit(response) => {
            if !matches!(shell.home_camera_state, HomeCameraState::Opening)
                || shell.home_open_target != Some(HomeOpenTarget::Edit)
            {
                return Task::none();
            }
            shell.command_in_flight = false;
            shell.home_open_target = None;
            shell.edit_error = None;
            shell.notice = Some(enter_edit_response_text(&response));
            if matches!(response, EnterEditModeResponse::EnteredEditMode(_)) {
                shell.home_camera_state = HomeCameraState::Connected;
                shell.camera_devices.clear();
                shell.camera_device_id = None;
                shell.notice = None;
            } else {
                shell.home_camera_state = HomeCameraState::Failed;
            }
            let _ = refresh::latest_values(shell);
            Task::none()
        }
        Message::SelectStage(stage_id) => {
            shell.stage_selection.select(stage_id.clone());
            shell.edit_error = None;
            shell.roi_selection.cancel();
            shell.color_extraction = ColorExtractionState::Idle;
            shell.shape_authoring.clear();
            shell.new_stage_editor = None;
            let screen = shell.started.as_ref().and_then(|runtime| {
                if let Screen::Edit(screen) = &runtime.snapshot.screen {
                    Some(screen.clone())
                } else {
                    None
                }
            });
            if let Some(screen) = screen.as_ref() {
                refresh::sync_shape_form_from_snapshot(
                    &mut shell.shape_form,
                    &mut shell.shape_display_name,
                    &mut shell.shape_form_provenance,
                    shell.new_stage_editor,
                    shell.stage_selection.selected(),
                    screen,
                );
            }
            Task::none()
        }
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}

pub(crate) fn clear_home_camera(shell: &mut Shell) {
    shell.camera_devices.clear();
    shell.camera_device_id = None;
    shell.home_camera_state = HomeCameraState::Unselected;
    shell.home_open_target = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::DecisionRule;

    #[test]
    fn blank_config_is_valid_v2_json_and_uses_the_file_name() {
        let config =
            crate::scheme::decode(&blank_config_bytes(std::path::Path::new("待检\"方案.json")))
                .unwrap();

        assert_eq!(config.scheme_id.as_str(), "new_scheme");
        assert_eq!(config.revision, 1);
        assert_eq!(config.name, "待检\"方案");
        assert!(config.stages.is_empty());
        assert_eq!(config.decision_rule, DecisionRule::AlwaysPass);
    }

    #[test]
    fn creation_result_selects_only_a_successfully_written_file() {
        let original = std::path::PathBuf::from("original.json");
        let created = std::path::PathBuf::from("created.json");
        let mut shell = Shell {
            candidate_path: Some(original.clone()),
            camera_device_id: Some("camera".into()),
            dialog_open: true,
            ..Shell::default()
        };

        let _ = update_session(
            &mut shell,
            Message::FileCreated(Some(Err("无法写入".into()))),
        );
        assert_eq!(shell.candidate_path, Some(original));
        assert_eq!(shell.camera_device_id.as_deref(), Some("camera"));
        assert_eq!(shell.notice.as_deref(), Some("无法写入"));
        assert!(!shell.dialog_open);

        shell.dialog_open = true;
        let _ = update_session(&mut shell, Message::FileCreated(Some(Ok(created.clone()))));
        assert_eq!(shell.candidate_path, Some(created));
        assert!(shell.camera_device_id.is_none());
        assert_eq!(shell.home_camera_state, HomeCameraState::Unselected);
        assert_eq!(shell.notice.as_deref(), Some("已新建并选择空白配置"));
        assert!(!shell.dialog_open);
    }
}
