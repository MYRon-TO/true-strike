//! One-shot openings stay private until the driver commits the entire batch.
use super::*;
use crate::camera::{
    actor::{CameraActor, CameraSession, spawn_camera_session},
    message::{CameraStopReason, OpenCameraResponse, StopCameraResponse},
};
use std::collections::HashSet;
use std::{collections::HashMap, task::Poll};
use tokio::task::JoinSet;

mod pairing;

#[cfg(test)]
mod tests;

pub(super) type Stops = HashMap<String, watch::Receiver<bool>>;

pub(super) async fn wait_stops(stops: Stops) {
    for mut stopped in stops.into_values() {
        stopped
            .wait_for(|done| *done)
            .await
            .expect("camera stop task dropped confirmation");
    }
}

pub(super) async fn open_device(
    camera: &CameraSessionDependencies,
    device: &str,
) -> Result<CameraSession, CameraUnavailableReason> {
    let session = spawn_camera_session(
        camera.factory.clone(),
        camera.clock.clone(),
        camera.frame_ids.clone(),
    );
    match session.actor.client.open(device.to_owned()).await {
        OpenCameraResponse::CameraCapturing => Ok(session),
        OpenCameraResponse::CameraOpenFailed(error) => {
            session
                .actor
                .completion
                .await
                .expect("failed camera actor panicked or was cancelled");
            Err(CameraUnavailableReason::OpenFailed(error))
        }
    }
}

pub(super) enum ModePreparationError {
    Scheme(AppCommandError),
    Binding(BindingInvalid),
    Camera(CameraUnavailable),
}

pub(super) async fn prepare_production_mode(
    manager: SchemeManager,
    camera: CameraSessionDependencies,
    path: PathBuf,
    assignments: Vec<ChannelAssignment>,
    available: Available,
) -> Result<(LoadedProductionScheme, OpenBatch), ModePreparationError> {
    let loaded = manager
        .load_for_production(path)
        .await
        .map_err(ModePreparationError::Scheme)?;
    let channels: Vec<_> = loaded
        .plan
        .channels()
        .iter()
        .map(|c| c.channel_id().clone())
        .collect();
    let selected = validate_bindings(
        &channels,
        &assignments,
        BindingScope::Production,
        &available.known,
    )
    .map_err(ModePreparationError::Binding)?;
    let opened = OpenBatch::open(camera, selected, available)
        .await
        .map_err(ModePreparationError::Camera)?;
    Ok((loaded, opened))
}

pub(super) struct Available {
    pub known: HashSet<String>,
    captures: HashMap<String, CaptureId>,
    stops: Stops,
}

pub(super) struct OpenBatch {
    opened: HashMap<CaptureId, CameraSession>,
    targets: Vec<(CameraBinding, CaptureId)>,
}

impl OpenBatch {
    pub(super) async fn open(
        camera: CameraSessionDependencies,
        bindings: Vec<CameraBinding>,
        available: Available,
    ) -> Result<Self, CameraUnavailable> {
        let Available {
            captures,
            mut stops,
            ..
        } = available;
        let mut batch = Self {
            opened: HashMap::new(),
            targets: Vec::new(),
        };
        for binding in bindings {
            if let Some(&id) = captures.get(&binding.device_id) {
                batch.targets.push((binding, id));
                continue;
            }
            if let Some(mut stopped) = stops.remove(&binding.device_id) {
                stopped
                    .wait_for(|done| *done)
                    .await
                    .expect("camera stop task dropped confirmation");
            }
            match open_device(&camera, &binding.device_id).await {
                Ok(session) => {
                    let id = session.frames.capture_id();
                    batch.opened.insert(id, session);
                    batch.targets.push((binding, id));
                }
                Err(reason) => {
                    batch.rollback().await;
                    return Err(CameraUnavailable {
                        channel_id: binding.channel_id,
                        reason,
                    });
                }
            }
        }
        Ok(batch)
    }

    pub(super) async fn rollback(self) {
        let mut stops = JoinSet::new();
        for session in self.opened.into_values() {
            stops.spawn(async move {
                stop(&session.actor).await;
                session.stopping.await.expect("camera dropped stop notice");
                release(session.actor).await;
            });
        }
        stops.join_all().await;
    }
}

async fn stop(actor: &CameraActor) {
    assert_eq!(actor.client.stop().await, StopCameraResponse::CameraStopped);
}

async fn release(actor: CameraActor) {
    actor.shutdown.finish(actor.completion).await;
}

struct Capture {
    device: String,
    session: CameraSession,
}

struct Pairing {
    id: PairingId,
    source: PairingSource,
    devices: HashSet<String>,
    previews: HashMap<String, CaptureId>,
    // Revoked previews can still owe a reliable device-close acknowledgement.
    interrupted: HashMap<String, CaptureId>,
}

#[derive(Default)]
pub(super) struct Sessions {
    active: HashMap<CaptureId, Capture>,
    bindings: HashMap<ChannelId, CaptureId>,
    interrupted_bindings: HashMap<ChannelId, CaptureId>,
    pairing: Option<Pairing>,
    retiring: JoinSet<(CaptureId, String, CameraActor)>,
    closing: HashMap<String, (CaptureId, watch::Receiver<bool>)>,
    releasing: JoinSet<()>,
    awaiting_close: Vec<CameraActor>,
}

impl Sessions {
    fn publish(&self, store: &mut ChannelFrameStore) {
        store.publish(
            self.bindings.clone(),
            self.active
                .iter()
                .map(|(id, c)| (*id, c.session.frames.clone()))
                .collect(),
            self.pairing.as_ref().map(|p| (p.id, p.previews.clone())),
        );
    }

    pub(super) fn stops(&self) -> Stops {
        self.closing
            .iter()
            .map(|(device, (_, rx))| (device.clone(), rx.clone()))
            .collect()
    }

    pub(super) fn reap_interrupted(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) {
        let interrupted: Vec<_> = self
            .active
            .iter()
            .filter(|(_, c)| c.session.frames.interrupted())
            .map(|(id, _)| *id)
            .collect();
        for id in interrupted {
            self.interrupted_capture(id, store, status, false);
        }
    }

    pub(super) fn available(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) -> Available {
        self.reap_interrupted(store, status);
        let mut known = self.pairing.as_ref().unwrap().devices.clone();
        known.extend(
            self.bindings
                .values()
                .map(|id| self.active[id].device.clone()),
        );
        Available {
            known,
            captures: self
                .active
                .iter()
                .map(|(id, c)| (c.device.clone(), *id))
                .collect(),
            stops: self.stops(),
        }
    }

    pub(super) fn check_retained(
        &self,
        assignments: &[ChannelAssignment],
        retained: &[(ChannelId, CaptureId)],
    ) -> Result<(), CameraUnavailable> {
        for (channel, expected) in retained {
            let device = assignments
                .iter()
                .find(|a| &a.channel_id == channel)
                .and_then(|a| a.device_id.as_ref());
            if self.bindings.get(channel) != Some(expected)
                || !self.active.get(expected).is_some_and(|capture| {
                    Some(&capture.device) == device && !capture.session.frames.interrupted()
                })
            {
                return Err(CameraUnavailable {
                    channel_id: channel.clone(),
                    reason: CameraUnavailableReason::CaptureInterrupted,
                });
            }
        }
        Ok(())
    }

    pub(super) fn check_production(
        &self,
        id: PairingId,
        state: &AppState,
        path: &std::path::Path,
    ) -> Result<(), PairingInvalid> {
        self.check_pairing(id, state, None)?;
        if !matches!(&self.pairing.as_ref().unwrap().source, PairingSource::Production(source) if source == path)
        {
            return Err(PairingInvalid::SourceMismatch);
        }
        Ok(())
    }

    pub(super) fn reader(&self, id: &ChannelId) -> Option<&LatestFrameReader> {
        Some(&self.active.get(self.bindings.get(id)?)?.session.frames)
    }

    fn insert(&mut self, device: String, session: CameraSession) -> CaptureId {
        let id = session.frames.capture_id();
        assert!(!self.active.values().any(|c| c.device == device));
        assert!(
            self.active
                .insert(id, Capture { device, session })
                .is_none()
        );
        id
    }

    pub(super) fn commit(
        &mut self,
        batch: &mut OpenBatch,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) -> Result<Vec<CameraBinding>, CameraUnavailable> {
        let unavailable = |binding: &CameraBinding| CameraUnavailable {
            channel_id: binding.channel_id.clone(),
            reason: CameraUnavailableReason::CaptureInterrupted,
        };
        let mut readers = Vec::with_capacity(batch.targets.len());
        for (binding, id) in &batch.targets {
            let session = batch
                .opened
                .get(id)
                .or_else(|| {
                    self.active
                        .get(id)
                        .filter(|c| c.device == binding.device_id)
                        .map(|c| &c.session)
                })
                .ok_or_else(|| unavailable(binding))?;
            readers.push(session.frames.clone());
        }
        // Validated bindings are one-to-one. Only the driver locks multiple
        // positions; each capture worker locks just its own when interrupting.
        let guards: Vec<_> = readers.iter().map(|r| r.guard_invalidation()).collect();
        for ((binding, _), reader) in batch.targets.iter().zip(&readers) {
            if reader.interrupted() {
                return Err(unavailable(binding));
            }
        }
        let mut projection = CameraProjection::default();
        self.pairing = None;
        self.bindings.clear();
        self.interrupted_bindings.clear();
        let mut applied = Vec::new();
        for (binding, capture_id) in batch.targets.drain(..) {
            let CameraBinding {
                channel_id,
                device_id,
            } = binding.clone();
            if let Some(session) = batch.opened.remove(&capture_id) {
                self.insert(device_id.clone(), session);
            }
            self.bindings.insert(channel_id.clone(), capture_id);
            applied.push(binding);
            projection.channels.insert(
                channel_id,
                CameraSessionStatus {
                    device_id,
                    capture_id,
                    actor: CameraActorProjection::Capturing,
                },
            );
        }
        let retained: HashSet<_> = self.bindings.values().copied().collect();
        for id in self
            .active
            .keys()
            .copied()
            .filter(|id| !retained.contains(id))
            .collect::<Vec<_>>()
        {
            self.start_stop(id, status, false, CameraStopReason::Requested);
        }
        self.publish(store);
        drop(guards);
        status.send_replace(projection);
        Ok(applied)
    }

    fn interrupted_capture(
        &mut self,
        id: CaptureId,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
        notified: bool,
    ) {
        self.bindings.retain(|channel, capture| {
            if *capture == id {
                self.interrupted_bindings.insert(channel.clone(), id);
            }
            *capture != id
        });
        let device = &self.active[&id].device;
        if let Some(p) = &mut self.pairing
            && p.previews.remove(device) == Some(id)
        {
            p.interrupted.insert(device.clone(), id);
        }
        self.start_stop(id, status, notified, CameraStopReason::CaptureInterrupted);
        self.publish(store);
    }

    fn project(
        status: &watch::Sender<CameraProjection>,
        id: CaptureId,
        actor: CameraActorProjection,
    ) {
        status.send_modify(|projection| {
            for channel in projection
                .channels
                .values_mut()
                .filter(|c| c.capture_id == id)
            {
                channel.actor = actor;
            }
            if let Some(p) = &mut projection.pairing {
                for preview in p.previews.values_mut().filter(|c| c.capture_id == id) {
                    preview.actor = actor;
                }
            }
        });
    }

    fn start_stop(
        &mut self,
        id: CaptureId,
        status: &watch::Sender<CameraProjection>,
        notified: bool,
        reason: CameraStopReason,
    ) {
        let Capture { device, session } = self.active.remove(&id).unwrap();
        let (done, rx) = watch::channel(false);
        self.closing.insert(device.clone(), (id, rx));
        let projection = status.clone();
        if reason == CameraStopReason::CaptureInterrupted {
            Self::project(status, id, CameraActorProjection::Stopping(reason));
        }
        self.retiring.spawn(async move {
            // Requested stops are not observable until the actor has stopped publishing.
            let observe = async {
                if reason == CameraStopReason::Requested {
                    let mut states = session.actor.client.projection();
                    let actor = *states
                        .wait_for(|state| {
                            matches!(
                                state,
                                CameraActorProjection::Stopping(_)
                                    | CameraActorProjection::Stopped(_)
                            )
                        })
                        .await
                        .expect("camera closed before stop");
                    Self::project(&projection, id, actor);
                }
            };
            tokio::join!(stop(&session.actor), observe);
            if !notified {
                session.stopping.await.expect("camera dropped stop notice");
            }
            done.send_replace(true);
            (id, device, session.actor)
        });
    }

    fn stopped(
        &mut self,
        (id, device, actor): (CaptureId, String, CameraActor),
        status: &watch::Sender<CameraProjection>,
    ) -> CameraActor {
        if self
            .closing
            .get(&device)
            .is_some_and(|(current, _)| *current == id)
        {
            self.closing.remove(&device);
        }
        if let Some(p) = &mut self.pairing
            && p.interrupted.get(&device) == Some(&id)
        {
            p.interrupted.remove(&device);
        }
        self.interrupted_bindings
            .retain(|_, capture| *capture != id);
        Self::project(status, id, *actor.client.projection().borrow());
        actor
    }

    // Each reliable notice is polled only with the capture that owns its receiver.
    pub(super) async fn event(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) {
        tokio::select! {
            id = std::future::poll_fn(|cx| {
                for (id,c) in &mut self.active {
                    if let Poll::Ready(reason) = Pin::new(&mut c.session.stopping).poll(cx) {
                        assert_eq!(reason.expect("camera dropped stop notice"),CameraStopReason::CaptureInterrupted);
                        return Poll::Ready(*id);
                    }
                }
                Poll::Pending
            }) => self.interrupted_capture(id,store,status,true),
            result = self.retiring.join_next(), if !self.retiring.is_empty() => {
                let actor = self.stopped(result.unwrap().expect("camera stop task failed"), status);
                self.releasing.spawn(release(actor));
            },
            result = self.releasing.join_next(), if !self.releasing.is_empty() => result.unwrap().expect("camera release failed"),
        }
    }

    pub(super) fn remove_channel(
        &mut self,
        channel: &ChannelId,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) -> Stops {
        let capture = self
            .bindings
            .remove(channel)
            .or_else(|| self.interrupted_bindings.remove(channel));
        if let Some(id) = capture {
            if let Some(pairing) = &mut self.pairing {
                pairing.previews.retain(|_, preview| *preview != id);
                pairing.interrupted.retain(|_, preview| *preview != id);
            }
            if self.active.contains_key(&id) {
                self.start_stop(id, status, false, CameraStopReason::Requested);
            }
            self.publish(store);
        }
        status.send_modify(|map| {
            if let Some(removed) = map.channels.remove(channel)
                && let Some(pairing) = &mut map.pairing
            {
                pairing
                    .previews
                    .retain(|_, preview| preview.capture_id != removed.capture_id);
            }
        });
        self.closing
            .iter()
            .filter(|(_, (id, _))| Some(*id) == capture)
            .map(|(device, (_, stopped))| (device.clone(), stopped.clone()))
            .collect()
    }

    pub(super) fn has_stops(&self) -> bool {
        !self.active.is_empty() || !self.retiring.is_empty()
    }

    // Revoke preview access immediately. Keep ownership until stop_all joins every actor.
    pub(super) fn end_pairing(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) {
        if self.pairing.take().is_some() {
            store.commit(
                self.bindings
                    .iter()
                    .map(|(channel, id)| (channel.clone(), self.active[id].session.frames.clone()))
                    .collect(),
            );
            status.send_modify(|p| p.pairing = None);
        }
    }

    pub(super) async fn stop_all(&mut self, status: watch::Sender<CameraProjection>) {
        for id in self.active.keys().copied().collect::<Vec<_>>() {
            self.start_stop(id, &status, false, CameraStopReason::Requested);
        }
        while let Some(result) = self.retiring.join_next().await {
            let actor = self.stopped(result.expect("camera stop task failed"), &status);
            self.awaiting_close.push(actor);
        }
    }

    pub(super) async fn finish(mut self) {
        for actor in self.awaiting_close {
            self.releasing.spawn(release(actor));
        }
        self.releasing.join_all().await;
    }
}
