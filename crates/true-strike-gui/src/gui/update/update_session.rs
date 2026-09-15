use super::*;

pub(crate) async fn launch_application(
    launcher: Arc<dyn ApplicationLauncher>,
) -> Arc<Mutex<Option<ApplicationPort>>> {
    Arc::new(Mutex::new(Some(launcher.launch().await)))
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
