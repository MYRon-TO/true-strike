use super::*;

pub(crate) async fn launch_application(
    launcher: Arc<dyn ApplicationLauncher>,
) -> Arc<Mutex<Option<ApplicationPort>>> {
    Arc::new(Mutex::new(Some(launcher.launch().await)))
}

fn desktop_directory() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join("Desktop"))
}

pub(in crate::gui) fn blank_config_bytes(
    path: &std::path::Path,
    channel: &ChannelId,
    display_name: &str,
) -> Vec<u8> {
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
    serde_json::to_vec_pretty(&serde_json::json!({
        "format_version": 3,
        "scheme_id": "new_scheme",
        "revision": 1,
        "name": name,
        "channels": [{
            "channel_id": channel.as_str(),
            "display_name": display_name,
            "stages": []
        }],
        "decision_rule": {"kind": "always_pass"}
    }))
    .expect("blank configuration is serializable")
}

fn begin(shell: &mut Shell, request: HomeRequest) -> u64 {
    shell.command_in_flight = true;
    shell.home_request = Some(request);
    shell.notice = None;
    shell.devices.generation += 1;
    shell.devices.generation
}

// Watch snapshots may switch screens before the reliable open response arrives.
fn finish(shell: &mut Shell, request: HomeRequest, generation: u64) -> bool {
    if shell.home_request != Some(request) || generation != shell.devices.generation {
        return false;
    }
    shell.command_in_flight = false;
    shell.home_request = None;
    true
}

pub(super) fn update_session(shell: &mut Shell, message: Message) -> Task<Message> {
    let home_ready = !shell.command_in_flight
        && !shell.dialog_open
        && shell
            .started
            .as_ref()
            .is_some_and(|runtime| matches!(runtime.snapshot.screen, Screen::Home));
    if let Some(id) = shell.devices.pairing
        && !shell.command_in_flight
        && ((home_ready
            && matches!(
                message,
                Message::ListChannels | Message::EnumerateCameras | Message::EnterEdit
            ))
            || (shell.dialog_open
                && matches!(
                    message,
                    Message::FileChosen(Some(_)) | Message::FileCreated(Some(Ok(_)))
                )))
    {
        let client = shell.started.as_ref().unwrap().client.clone();
        shell.command_in_flight = true;
        return Task::perform(
            async move { client.cancel_pairing(id).await },
            move |response| Message::PairingCancelled(id, Box::new(message.clone()), response),
        );
    }
    match message {
        Message::PairingCancelled(id, next, response) => {
            if shell.devices.pairing != Some(id) || !shell.command_in_flight {
                return Task::none();
            }
            shell.command_in_flight = false;
            if matches!(
                response,
                CancelPairingResponse::PairingCancelled
                    | CancelPairingResponse::PairingInvalid(
                        crate::app_controller::message::PairingInvalid::StalePairing
                    )
            ) {
                shell.devices.reset();
                update_session(shell, *next)
            } else {
                shell.dialog_open = false;
                shell.notice = Some("未能取消设备配对".into());
                Task::none()
            }
        }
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
            shell
                .stage_selection
                .reconcile(&snapshot.screen, shell.edit_channel.as_ref());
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
        Message::ChooseFile if home_ready => {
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
            if !shell.dialog_open {
                return Task::none();
            }
            shell.dialog_open = false;
            if let Some(path) = path {
                shell.candidate_path = Some(path);
                clear_home_camera(shell);
                shell.notice = None;
            }
            Task::none()
        }
        Message::FirstChannelId(value) => {
            shell.first_channel_id = value;
            Task::none()
        }
        Message::FirstChannelName(value) => {
            shell.first_channel_name = value;
            Task::none()
        }
        Message::CreateFile if home_ready => {
            let Ok(channel) = ChannelId::new(&shell.first_channel_id) else {
                shell.notice = Some(
                    "通道 ID 须以小写字母开头，仅限小写字母、数字、下划线，最多 64 字符".into(),
                );
                return Task::none();
            };
            let name = shell.first_channel_name.clone();
            if name.trim().is_empty()
                || name.chars().count() > 128
                || name.chars().any(char::is_control)
            {
                shell.notice = Some("通道展示名需为 1 至 128 个可见字符".into());
                return Task::none();
            }
            shell.dialog_open = true;
            Task::perform(
                async move {
                    let mut dialog = rfd::AsyncFileDialog::new()
                        .add_filter("JSON 方案文件", &["json"])
                        .set_file_name("新建方案.json");
                    if let Some(desktop) = desktop_directory() {
                        dialog = dialog.set_directory(desktop);
                    }
                    let file = dialog.save_file().await?;
                    let path = file.path().to_path_buf();
                    Some(
                        std::fs::write(&path, blank_config_bytes(&path, &channel, &name))
                            .map(|()| path)
                            .map_err(|error| format!("新建配置文件失败：{error}")),
                    )
                },
                Message::FileCreated,
            )
        }
        Message::CreateFile => Task::none(),
        Message::FileCreated(result) => {
            if !shell.dialog_open {
                return Task::none();
            }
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
        Message::ListChannels
        | Message::EnumerateCameras
        | Message::EnterEdit
        | Message::EnterProduction
            if !home_ready || shell.candidate_path.is_none() =>
        {
            Task::none()
        }
        Message::ListChannels => {
            clear_home_camera(shell);
            let generation = begin(shell, HomeRequest::Channels);
            let client = shell.started.as_ref().unwrap().client.clone();
            let path = shell.candidate_path.clone().unwrap();
            Task::perform(
                async move { client.list_scheme_channels(path).await },
                move |response| Message::ChannelsListed(generation, response),
            )
        }
        Message::ChannelsListed(generation, response) => {
            if !finish(shell, HomeRequest::Channels, generation) {
                return Task::none();
            }
            match response {
                ListSchemeChannelsResponse::SchemeChannels(channels) => {
                    if channels.is_empty() {
                        shell.notice = Some("方案没有通道，请先编辑".into());
                    }
                    shell.home_channels = channels;
                }
                error => shell.notice = Some(texts::channel_query_error(&error)),
            }
            Task::none()
        }
        Message::EnumerateCameras => {
            if shell.home_channels.is_empty() {
                return Task::none();
            }
            shell.devices.reset();
            let generation = begin(shell, HomeRequest::Enumerate);
            let client = shell.started.as_ref().unwrap().client.clone();
            let path = shell.candidate_path.clone().unwrap();
            Task::perform(
                async move { client.begin_pairing(PairingSource::Production(path)).await },
                move |response| Message::CamerasEnumerated(generation, response),
            )
        }
        Message::CamerasEnumerated(generation, response) => {
            if !finish(shell, HomeRequest::Enumerate, generation) {
                return Task::none();
            }
            match response {
                BeginPairingResponse::PairingStarted {
                    pairing_id,
                    devices,
                } => {
                    shell.devices.pairing = Some(pairing_id);
                    if devices.is_empty() {
                        shell.notice = Some("未发现摄像头，请连接后重新枚举".into());
                    }
                    shell.devices.available = devices;
                }
                BeginPairingResponse::EnumerationFailed(_) => {
                    shell.notice = Some("枚举摄像头失败，请刷新后重试".into())
                }
                BeginPairingResponse::InvalidMode(_) | BeginPairingResponse::PairingInvalid(_) => {
                    shell.notice = Some("当前模式无法枚举摄像头".into())
                }
                BeginPairingResponse::ShuttingDown => shell.notice = Some("系统正在关闭".into()),
            }
            Task::none()
        }
        Message::SelectCamera(generation, channel, device_id) => {
            if !shell.command_in_flight
                && !shell.dialog_open
                && generation == shell.devices.generation
                && (shell.home_channels.iter().any(|c| c.channel_id == channel)
                    || channels::can_select_device(shell, &channel))
                && shell
                    .devices
                    .available
                    .iter()
                    .any(|device| device.device_id == device_id)
            {
                shell.devices.selected.insert(channel, device_id);
                shell.notice = None;
            }
            Task::none()
        }
        Message::EnterEdit => {
            let generation = begin(shell, HomeRequest::Edit);
            let client = shell.started.as_ref().unwrap().client.clone();
            let path = shell.candidate_path.clone().unwrap();
            Task::perform(
                async move { client.enter_edit_mode(path).await },
                move |response| Message::EnteredEdit(generation, response),
            )
        }
        Message::EnterProduction => {
            let Some(bindings) = shell.devices.bindings(&shell.home_channels) else {
                shell.notice = Some("请为全部通道选择摄像头".into());
                return Task::none();
            };
            let Some(pairing_id) = shell.devices.pairing else {
                shell.notice = Some("请重新枚举摄像头".into());
                return Task::none();
            };
            let generation = begin(shell, HomeRequest::Production);
            let client = shell.started.as_ref().unwrap().client.clone();
            let path = shell.candidate_path.clone().unwrap();
            Task::perform(
                async move {
                    client
                        .enter_production_mode(path, pairing_id, bindings)
                        .await
                },
                move |response| Message::Entered(generation, response),
            )
        }
        Message::EnteredEdit(generation, response) => {
            if !finish(shell, HomeRequest::Edit, generation) {
                return Task::none();
            }
            if matches!(response, EnterEditModeResponse::EnteredEditMode(_)) {
                clear_home_camera(shell);
            } else {
                shell.notice = Some(enter_edit_response_text(&response));
            }
            refresh::latest_values(shell)
        }
        Message::Entered(generation, response) => {
            if !finish(shell, HomeRequest::Production, generation) {
                return Task::none();
            }
            if matches!(
                response,
                EnterProductionModeResponse::EnteredProductionMode(_)
            ) {
                clear_home_camera(shell);
            } else {
                if texts::production_channels_changed(&response) {
                    shell.home_channels.clear();
                    shell.devices.available.clear();
                    shell.devices.selected.clear();
                }
                shell.notice = Some(enter_response_text(&response));
            }
            refresh::latest_values(shell)
        }
        Message::SelectProductionStage(channel, stage) => {
            shell.production_stages.insert(channel, stage);
            Task::none()
        }
        Message::SelectResult(inspection, channel) => {
            if let Some(presentation) = shell
                .started
                .as_ref()
                .and_then(|runtime| frames::presentation(&runtime.snapshot.screen))
                && presentation.metadata().inspection_id() == inspection
                && let Some(image) = frames::PinnedImage::new(presentation, &channel)
            {
                shell.presentation = Some(image);
            }
            Task::none()
        }
        Message::SelectStage(stage_id) => {
            if operator_editor::editor_locked(shell) {
                return Task::none();
            }
            let changed = shell.stage_selection.selected() != Some(&stage_id);
            shell.stage_selection.select(stage_id.clone());
            if shell.stage_selection.selected() != Some(&stage_id) {
                return Task::none();
            }
            if changed || shell.new_stage_editor.is_some() || shell.workspace.new_stage {
                channels::reset_target(shell);
            }
            refresh::sync_selected_shape(shell);
            Task::none()
        }
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}

pub(crate) fn clear_home_camera(shell: &mut Shell) {
    shell.home_channels.clear();
    shell.devices.reset();
    if shell.home_request.take().is_some() {
        shell.command_in_flight = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::DecisionRule;

    #[test]
    fn blank_config_is_valid_v3_json_and_uses_the_file_name() {
        let config = crate::scheme::decode(&blank_config_bytes(
            std::path::Path::new("待检\"方案.json"),
            &ChannelId::new("front").unwrap(),
            "正面",
        ))
        .unwrap();

        assert_eq!(config.scheme_id.as_str(), "new_scheme");
        assert_eq!(config.revision, 1);
        assert_eq!(config.name, "待检\"方案");
        assert_eq!(config.channels.len(), 1);
        assert_eq!(config.channels[0].channel_id.as_str(), "front");
        assert_eq!(config.channels[0].display_name, "正面");
        assert!(config.channels[0].stages.is_empty());
        assert_eq!(config.decision_rule, DecisionRule::AlwaysPass);
    }

    #[test]
    fn creation_result_selects_only_a_successfully_written_file() {
        let original = std::path::PathBuf::from("original.json");
        let created = std::path::PathBuf::from("created.json");
        let mut shell = Shell {
            candidate_path: Some(original.clone()),
            dialog_open: true,
            ..Shell::default()
        };

        shell
            .devices
            .selected
            .insert(ChannelId::new("main").unwrap(), "camera".into());
        let _ = update_session(
            &mut shell,
            Message::FileCreated(Some(Err("无法写入".into()))),
        );
        assert_eq!(shell.candidate_path, Some(original));
        assert_eq!(shell.devices.selected.len(), 1);
        assert_eq!(shell.notice.as_deref(), Some("无法写入"));
        assert!(!shell.dialog_open);

        shell.dialog_open = true;
        let _ = update_session(&mut shell, Message::FileCreated(Some(Ok(created.clone()))));
        assert_eq!(shell.candidate_path, Some(created));
        assert!(shell.devices.selected.is_empty());
        assert_eq!(shell.notice.as_deref(), Some("已新建并选择空白配置"));
        assert!(!shell.dialog_open);
    }
}
