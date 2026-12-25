//! Transient device workspace. Only a complete confirmation changes channel bindings.
use super::*;
use crate::app_controller::message::{
    ApplyEditBindingsResponse as Applied, CameraUnavailable, CameraUnavailableReason, CaptureId,
    PairingInvalid, StartDevicePreviewResponse as Started, StopDevicePreviewResponse as Stopped,
};
use std::collections::BTreeSet;
mod view;
pub(super) use view::view;

#[derive(Clone, PartialEq)]
pub(super) enum End {
    Channel(ChannelId),
    Device(String),
}
#[derive(Clone)]
pub(super) enum Action {
    BeginEdit,
    Reply(u64, Reply),
    Choose(End),
    Clear(ChannelId),
    Zoom(String),
    Preview(String, bool),
    Refresh(bool),
    Restart,
    Cancel,
    Apply,
}
#[derive(Clone)]
pub(super) enum Reply {
    Began(BeginPairingResponse),
    Started(String, Started),
    Stopped(String, Stopped),
    Applied(Applied),
    Cancelled(Option<Box<Message>>, CancelPairingResponse),
}
#[derive(Default)]
pub(super) struct DeviceChoices {
    pub pairing: Option<PairingId>,
    pub generation: u64,
    pub available: Vec<CameraDeviceSummary>,
    pub selected: BTreeMap<ChannelId, String>,
    pub changed_scheme: bool,
    pub error: Option<String>,
    pending: Option<u64>,
    original: BTreeMap<ChannelId, (String, CaptureId)>,
    invalid: BTreeSet<ChannelId>,
    interrupted: BTreeSet<CaptureId>,
    previews: BTreeMap<String, frames::LivePreview>,
    preview_errors: BTreeMap<String, String>,
    pub failed_channel: Option<ChannelId>,
    focus: Option<End>,
    zoom: Option<String>,
    pub refresh_prompt: bool,
}
impl DeviceChoices {
    pub fn reset(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            ..Self::default()
        };
    }
    fn owner(&self, device: &str) -> Option<&ChannelId> {
        self.selected
            .iter()
            .find_map(|(id, d)| (d == device).then_some(id))
    }
    fn clear(&mut self, id: &ChannelId) {
        self.selected.remove(id);
        self.invalid.remove(id);
        self.focus = None;
    }
    fn assign(&mut self, id: ChannelId, device: String) {
        let other = self.owner(&device).cloned();
        let old = self.selected.remove(&id);
        let stale = self.invalid.remove(&id);
        if let Some(other) = other.filter(|other| other != &id) {
            self.clear(&other);
            if let Some(old) = old {
                if stale {
                    self.invalid.insert(other.clone());
                }
                self.selected.insert(other, old);
            }
        }
        self.selected.insert(id, device);
        self.focus = None;
    }
    pub fn reset_error(&mut self) {
        self.failed_channel = None;
        self.error = None;
    }
    fn clear_assignment_error(&mut self, notice: &mut Option<String>) {
        if self.failed_channel.is_some() {
            if self.error == *notice {
                *notice = None;
            }
            self.reset_error();
        }
    }
    pub fn preview_error(&self, device: &str) -> Option<&str> {
        self.preview_errors.get(device).map(String::as_str)
    }
    fn assigned_channel<'a>(&'a self, end: &'a End) -> Option<&'a ChannelId> {
        match end {
            End::Channel(id) => self.selected.contains_key(id).then_some(id),
            End::Device(key) => self.owner(key),
        }
    }
    fn opposite_selection(&self, end: &End) -> Option<&End> {
        self.focus.as_ref().filter(|selected| {
            matches!(
                (selected, end),
                (End::Device(_), End::Channel(_)) | (End::Channel(_), End::Device(_))
            )
        })
    }
    pub fn assignment_action(&self, end: &End) -> (&'static str, Action) {
        let choose = Action::Choose(end.clone());
        if self.focus.as_ref() == Some(end) {
            return ("取消选择", choose);
        }
        let assigned = self.assigned_channel(end);
        if let Some(selected) = self.opposite_selection(end) {
            if let (Some(source), Some(target)) = (self.assigned_channel(selected), assigned) {
                if source != target {
                    return ("互换", choose);
                }
                if self.invalid.contains(target) {
                    return ("重新分配", choose);
                }
                return ("撤销分配", Action::Clear(target.clone()));
            }
            return (
                match end {
                    End::Channel(_) => "分配到此通道",
                    End::Device(_) => "分配此设备",
                },
                choose,
            );
        }
        if let Some(id) = assigned {
            return ("撤销分配", Action::Clear(id.clone()));
        }
        (
            match end {
                End::Channel(_) => "选择通道",
                End::Device(_) => "选择设备",
            },
            choose,
        )
    }
    fn choose(&mut self, end: End, notice: &mut Option<String>) {
        match (self.focus.take(), end) {
            (Some(End::Device(d)), End::Channel(id)) | (Some(End::Channel(id)), End::Device(d)) => {
                self.clear_assignment_error(notice);
                self.assign(id, d)
            }
            (old, new) if old.as_ref() != Some(&new) => self.focus = Some(new),
            _ => (),
        }
    }
    pub fn reconcile_channels(&mut self, screen: &EditScreenSnapshot) {
        let exists = |id: &ChannelId| screen.draft.channels.iter().any(|c| &c.channel_id == id);
        self.selected.retain(|id, _| exists(id));
        self.original.retain(|id, _| exists(id));
        self.invalid.retain(exists);
        if matches!(&self.focus, Some(End::Channel(id)) if !exists(id)) {
            self.focus = None;
        }
    }
    pub fn bindings(&self, channels: &[ChannelSummary]) -> Option<Vec<ChannelAssignment>> {
        if channels.is_empty() || self.changed_scheme || !self.invalid.is_empty() {
            return None;
        }
        channels
            .iter()
            .map(|c| {
                Some(ChannelAssignment {
                    channel_id: c.channel_id.clone(),
                    device_id: Some(self.selected.get(&c.channel_id)?.clone()),
                })
            })
            .collect()
    }
    pub fn edit_bindings(
        &self,
        edit: &EditScreenSnapshot,
    ) -> (Vec<ChannelAssignment>, Vec<(ChannelId, CaptureId)>) {
        let mut retained = Vec::new();
        let assignments = edit
            .draft
            .channels
            .iter()
            .map(|c| {
                let channel_id = c.channel_id.clone();
                let device_id = self.selected.get(&channel_id).cloned();
                if let Some((original, capture)) = self.original.get(&channel_id)
                    && Some(original) == device_id.as_ref()
                {
                    retained.push((channel_id.clone(), *capture));
                }
                ChannelAssignment {
                    channel_id,
                    device_id,
                }
            })
            .collect();
        (assignments, retained)
    }
    pub fn failed(&mut self, error: &CameraUnavailable) {
        if error.reason == CameraUnavailableReason::CaptureInterrupted {
            self.invalid.insert(error.channel_id.clone());
            if self
                .original
                .get(&error.channel_id)
                .is_some_and(|(d, _)| Some(d) == self.selected.get(&error.channel_id))
            {
                self.original.remove(&error.channel_id);
            }
        }
        self.failed_channel = Some(error.channel_id.clone());
    }
    fn initialize(&mut self, status: &CameraStatus) {
        for (id, s) in status {
            if s.actor == CameraActorProjection::Capturing {
                self.original
                    .insert(id.clone(), (s.device_id.clone(), s.capture_id));
                self.selected.insert(id.clone(), s.device_id.clone());
                if !self.available.iter().any(|d| d.device_id == s.device_id) {
                    self.available.push(CameraDeviceSummary {
                        device_id: s.device_id.clone(),
                        display_name: "已绑定设备".into(),
                    });
                }
            }
        }
    }
    fn interrupt(&mut self, device: &str, capture: CaptureId) {
        if self.interrupted.insert(capture)
            && let Some(id) = self.owner(device).cloned()
        {
            self.invalid.insert(id);
        }
    }
    pub fn refresh(&mut self, runtime: &GuiRuntime) {
        let Some(id) = self.pairing else { return };
        let status = &runtime.snapshot.camera_status;
        // A watch update may skip the stopping state entirely.
        for (channel, (device, capture)) in self.original.clone() {
            if !status.get(&channel).is_some_and(|s| {
                s.capture_id == capture
                    && s.actor == CameraActorProjection::Capturing
                    && s.device_id == device
            }) {
                self.original.remove(&channel);
                self.interrupt(&device, capture);
            }
        }
        let Some(pair) = runtime
            .snapshot
            .pairing_status
            .as_ref()
            .filter(|p| p.pairing_id == id)
        else {
            self.previews.clear();
            return;
        };
        self.previews
            .retain(|device, _| pair.previews.contains_key(device));
        for (device, s) in &pair.previews {
            if s.actor != CameraActorProjection::Capturing {
                self.previews.remove(device);
                self.interrupt(device, s.capture_id);
                continue;
            }
            let frame = runtime
                .latest_frame
                .latest_for_preview(id, device, s.capture_id);
            self.previews
                .entry(device.clone())
                .or_default()
                .update(s.capture_id, frame);
        }
    }
    fn request(&mut self) -> u64 {
        self.generation += 1;
        self.pending = Some(self.generation);
        self.reset_error();
        self.generation
    }
}
fn send(
    shell: &mut Shell,
    future: impl std::future::Future<Output = Reply> + Send + 'static,
) -> Task<Message> {
    shell.command_in_flight = true;
    shell.notice = None;
    let generation = shell.devices.request();
    Task::perform(future, move |response| {
        Message::Pair(Action::Reply(generation, response))
    })
}
pub(super) fn begin(shell: &mut Shell, source: PairingSource) -> Task<Message> {
    let client = shell.started.as_ref().unwrap().client.clone();
    shell.devices.reset();
    shell.roi_selection.cancel();
    shell.workspace.layout.update(layout::Message::Dismiss);
    send(shell, async move {
        Reply::Began(client.begin_pairing(source).await)
    })
}
pub(super) fn cancel(shell: &mut Shell, next: Option<Message>) -> Task<Message> {
    let client = shell.started.as_ref().unwrap().client.clone();
    let id = shell.devices.pairing.unwrap();
    send(shell, async move {
        Reply::Cancelled(next.map(Box::new), client.cancel_pairing(id).await)
    })
}
fn blocked(shell: &Shell) -> bool {
    operator_editor::editor_locked(shell) || shell.dialog_open || shell.workspace.processing()
}

pub(super) fn edit_source(shell: &Shell) -> Option<PairingSource> {
    if blocked(shell) || shell.devices.pairing.is_some() {
        return None;
    }
    Some(PairingSource::Edit(
        workspace::screen(shell)?.mode_session_id,
    ))
}

pub(super) fn edit_button<'a>(shell: &Shell, label: &'a str) -> Element<'a, Message> {
    use iced::widget::tooltip;

    let message = edit_source(shell).map(|_| Message::Pair(Action::BeginEdit));
    let button = style::action(label, message);
    if shell.workspace.processing() {
        tooltip(
            button,
            style::caption("请先完成或取消待处理操作"),
            tooltip::Position::Top,
        )
        .style(style::panel_style)
        .into()
    } else {
        button.into()
    }
}

pub(super) fn update(shell: &mut Shell, action: Action) -> Task<Message> {
    if let Action::Reply(generation, reply) = action {
        if shell.devices.pending != Some(generation) {
            return Task::none();
        }
        shell.devices.pending = None;
        shell.command_in_flight = false;
        return deliver(shell, reply);
    }
    if matches!(action, Action::BeginEdit) {
        return edit_source(shell).map_or_else(Task::none, |source| begin(shell, source));
    }
    let (Some(runtime), Some(id)) = (&shell.started, shell.devices.pairing) else {
        return Task::none();
    };
    if blocked(shell) {
        return Task::none();
    }
    let edit = color_extraction::edit_screen(&runtime.snapshot.screen);
    let client = runtime.client.clone();
    let devices = &mut shell.devices;
    // Reject queued clicks on cards or channels removed by a refresh or draft update.
    match &action {
        Action::Choose(End::Channel(channel))
            if !edit.map_or_else(
                || shell.home_channels.iter().any(|c| &c.channel_id == channel),
                |e| e.draft.channels.iter().any(|c| &c.channel_id == channel),
            ) =>
        {
            return Task::none();
        }
        Action::Choose(End::Device(device)) | Action::Zoom(device) | Action::Preview(device, _)
            if !devices.available.iter().any(|d| &d.device_id == device) =>
        {
            return Task::none();
        }
        _ => (),
    }
    match action {
        Action::Choose(end) => devices.choose(end, &mut shell.notice),
        Action::Clear(channel) => {
            devices.clear_assignment_error(&mut shell.notice);
            devices.clear(&channel);
        }
        Action::Zoom(device) => {
            devices.zoom = (devices.zoom.as_ref() != Some(&device)).then_some(device)
        }
        Action::Refresh(show) => devices.refresh_prompt = show,
        Action::Restart if devices.refresh_prompt => {
            devices.refresh_prompt = false;
            let next = if edit.is_some() {
                Message::Pair(Action::BeginEdit)
            } else {
                Message::ListChannels
            };
            return cancel(shell, Some(next));
        }
        Action::Cancel => return cancel(shell, None),
        Action::Preview(device, start) => {
            devices.preview_errors.remove(&device);
            return send(shell, async move {
                if start {
                    Reply::Started(
                        device.clone(),
                        client.start_device_preview(id, device).await,
                    )
                } else {
                    Reply::Stopped(device.clone(), client.stop_device_preview(id, device).await)
                }
            });
        }
        Action::Apply if devices.invalid.is_empty() => {
            let Some(edit) = edit else {
                return Task::none();
            };
            let version = edit.draft.draft_version;
            let (assignments, retained) = devices.edit_bindings(edit);
            return send(shell, async move {
                Reply::Applied(
                    client
                        .apply_edit_bindings_with_retained(id, version, assignments, retained)
                        .await,
                )
            });
        }
        _ => (),
    }
    Task::none()
}
fn deliver(shell: &mut Shell, reply: Reply) -> Task<Message> {
    let devices = &mut shell.devices;
    let error = match reply {
        Reply::Began(BeginPairingResponse::PairingStarted {
            pairing_id,
            devices: available,
        }) => {
            devices.pairing = Some(pairing_id);
            devices.available = available;
            devices.initialize(&shell.started.as_ref().unwrap().snapshot.camera_status);
            None
        }
        Reply::Began(BeginPairingResponse::EnumerationFailed(_)) => {
            Some("枚举摄像头失败，请重试".into())
        }
        Reply::Began(_) => Some("当前无法开始配对".into()),
        Reply::Cancelled(
            next,
            CancelPairingResponse::PairingCancelled
            | CancelPairingResponse::PairingInvalid(PairingInvalid::StalePairing),
        ) => {
            devices.reset();
            shell.home_channels.clear();
            if let Some(next) = next {
                return super::update::update(shell, *next);
            }
            None
        }
        Reply::Cancelled(..) => {
            shell.dialog_open = false;
            Some("取消配对失败，请重试".into())
        }
        Reply::Started(device, Started::PreviewStarted(_))
        | Reply::Stopped(device, Stopped::PreviewStopped) => {
            devices.preview_errors.remove(&device);
            None
        }
        Reply::Started(device, Started::PreviewUnavailable { reason, .. }) => {
            let error = match reason {
                CameraUnavailableReason::OpenFailed(error) => texts::camera_open_error_text(error),
                CameraUnavailableReason::CaptureInterrupted => {
                    if let Some(channel) = devices.owner(&device).cloned() {
                        devices.invalid.insert(channel);
                    }
                    "采集中断，请重选".into()
                }
                CameraUnavailableReason::NotOpened => "摄像头未打开".into(),
            };
            devices.preview_errors.insert(device, error);
            None
        }
        Reply::Started(device, _) | Reply::Stopped(device, _) => {
            devices
                .preview_errors
                .insert(device, "操作失败，请刷新设备".into());
            None
        }
        Reply::Applied(Applied::EditBindingsApplied(_)) => {
            devices.reset();
            shell.notice = Some("设备配对已确认".into());
            None
        }
        Reply::Applied(Applied::CameraUnavailable(error)) => {
            devices.failed(&error);
            Some(texts::camera_unavailable_text(&error))
        }
        Reply::Applied(Applied::BindingInvalid(error)) => {
            devices.failed_channel = Some(error.channel_id.clone());
            Some(texts::binding_error_text(&error))
        }
        Reply::Applied(Applied::DraftVersionConflict { .. }) => {
            Some("草稿已变化，请核对后重试".into())
        }
        Reply::Applied(_) => Some("配对已失效，请刷新设备".into()),
    };
    if let Some(error) = error {
        shell.notice = Some(error.clone());
        devices.error = Some(error);
    }
    refresh::latest_values(shell)
}
