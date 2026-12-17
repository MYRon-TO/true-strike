//! One-shot openings stay private until the driver commits the entire batch.
use super::*;
use crate::camera::{
    actor::{CameraActor, CameraSession, spawn_camera_session},
    message::{CameraStopReason, OpenCameraResponse, StopCameraResponse},
};
use std::{collections::HashMap, task::Poll};
use tokio::task::{Id, JoinSet};

pub(super) enum ModePreparationError {
    Scheme(AppCommandError),
    Binding(BindingInvalid),
    Camera(CameraUnavailable),
}

pub(super) async fn prepare_production_mode(
    manager: SchemeManager,
    camera: CameraSessionDependencies,
    path: PathBuf,
    bindings: Vec<CameraBinding>,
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
    let selected = validate_bindings(&channels, &bindings, BindingScope::Production)
        .map_err(ModePreparationError::Binding)?;
    let opened = OpenBatch::open(camera, selected.to_open, selected.reused)
        .await
        .map_err(ModePreparationError::Camera)?;
    Ok((loaded, opened))
}

struct Opening {
    binding: CameraBinding,
    session: CameraSession,
}

pub(super) struct OpenBatch {
    opened: Vec<Opening>,
    reused: Vec<CameraBinding>,
}

impl OpenBatch {
    pub(super) async fn open(
        camera: CameraSessionDependencies,
        bindings: Vec<CameraBinding>,
        reused: Vec<CameraBinding>,
    ) -> Result<Self, CameraUnavailable> {
        let mut batch = Self {
            opened: Vec::new(),
            reused,
        };
        for binding in bindings {
            let session = spawn_camera_session(
                camera.factory.clone(),
                camera.clock.clone(),
                camera.frame_ids.clone(),
            );
            match session
                .actor
                .client
                .open_for_channel(binding.device_id.clone(), Some(binding.channel_id.clone()))
                .await
            {
                OpenCameraResponse::CameraCapturing => {
                    batch.opened.push(Opening { binding, session })
                }
                OpenCameraResponse::CameraOpenFailed(error) => {
                    session
                        .actor
                        .completion
                        .await
                        .expect("failed camera actor panicked or was cancelled");
                    batch.rollback().await;
                    return Err(CameraUnavailable {
                        channel_id: binding.channel_id,
                        reason: CameraUnavailableReason::OpenFailed(error),
                    });
                }
            }
        }
        Ok(batch)
    }

    pub(super) async fn rollback(self) {
        let mut stops = JoinSet::new();
        for opening in self.opened {
            stops.spawn(async move {
                let session = opening.session;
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

#[derive(Default)]
pub(super) struct Sessions {
    active: HashMap<ChannelId, Opening>,
    // A replacement may be committed while its predecessor is still closing.
    retiring: JoinSet<(ChannelId, CameraActor)>,
    latest_retirement: HashMap<ChannelId, Id>,
    releasing: JoinSet<()>,
}

impl Sessions {
    pub(super) fn bindings(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraStatus>,
    ) -> Vec<CameraBinding> {
        // A command and a notice can become ready in the same select turn.
        let interrupted: Vec<_> = self
            .active
            .iter()
            .filter(|(_, opening)| opening.session.frames.interrupted())
            .map(|(id, _)| id.clone())
            .collect();
        for id in interrupted {
            self.retire(id, store, status, false);
        }
        self.active
            .values()
            .map(|opening| opening.binding.clone())
            .collect()
    }

    pub(super) fn reader(&self, id: &ChannelId) -> Option<&LatestFrameReader> {
        self.active.get(id).map(|opening| &opening.session.frames)
    }

    pub(super) fn interrupted(&self, batch: &OpenBatch) -> Option<CameraUnavailable> {
        // The capture thread invalidates its position before sending `stopping`.
        let failed = batch
            .opened
            .iter()
            .find(|opening| opening.session.frames.interrupted())
            .map(|opening| &opening.binding)
            .or_else(|| {
                batch.reused.iter().find(|binding| {
                    self.reader(&binding.channel_id)
                        .is_none_or(|reader| reader.interrupted())
                })
            });
        failed.map(|binding| CameraUnavailable {
            channel_id: binding.channel_id.clone(),
            reason: CameraUnavailableReason::CaptureInterrupted,
        })
    }

    pub(super) fn commit(
        &mut self,
        batch: OpenBatch,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraStatus>,
    ) {
        if batch.opened.is_empty() {
            return;
        }
        let mut projection = status.borrow().clone();
        for opening in batch.opened {
            let id = opening.binding.channel_id.clone();
            self.latest_retirement.remove(&id);
            projection.insert(id.clone(), CameraActorProjection::Capturing);
            assert!(self.active.insert(id, opening).is_none());
        }
        store.commit(
            self.active
                .iter()
                .map(|(id, opening)| (id.clone(), opening.session.frames.clone()))
                .collect(),
        );
        status.send_replace(projection);
    }

    fn retire(
        &mut self,
        id: ChannelId,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraStatus>,
        notified: bool,
    ) {
        let opening = self.active.remove(&id).unwrap();
        assert!(store.remove_if_current(&id, &opening.session.frames));
        status.send_modify(|map| {
            map.insert(
                id.clone(),
                CameraActorProjection::Stopping(CameraStopReason::CaptureInterrupted),
            );
        });
        let channel = id.clone();
        let task = self.retiring.spawn(async move {
            if !notified {
                assert_eq!(
                    opening
                        .session
                        .stopping
                        .await
                        .expect("camera dropped stop notice"),
                    CameraStopReason::CaptureInterrupted
                );
            }
            stop(&opening.session.actor).await;
            (channel, opening.session.actor)
        });
        self.latest_retirement.insert(id, task.id());
    }

    fn stopped(
        &mut self,
        task: Id,
        (id, actor): (ChannelId, CameraActor),
        status: &watch::Sender<CameraStatus>,
    ) {
        if self.latest_retirement.get(&id) == Some(&task) {
            self.latest_retirement.remove(&id);
            let stopped = *actor.client.projection().borrow();
            status.send_modify(|map| {
                map.insert(id, stopped);
            });
        }
        self.releasing.spawn(release(actor));
    }

    // Poll only the exact opening owned by this map. No queued notice can be
    // reinterpreted as a notification about a later use of the same channel.
    pub(super) async fn event(
        &mut self,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraStatus>,
    ) {
        tokio::select! {
            id = std::future::poll_fn(|cx| {
                for (id, opening) in &mut self.active {
                    if let Poll::Ready(reason) = Pin::new(&mut opening.session.stopping).poll(cx) {
                        assert_eq!(reason.expect("camera dropped stop notice"), CameraStopReason::CaptureInterrupted);
                        return Poll::Ready(id.clone());
                    }
                }
                Poll::Pending
            }) => self.retire(id, store, status, true),
            result = self.retiring.join_next_with_id(), if !self.retiring.is_empty() => {
                let (task, stopped) = result.unwrap().expect("camera stop task failed");
                self.stopped(task, stopped, status);
            }
            result = self.releasing.join_next(), if !self.releasing.is_empty() => result.unwrap().expect("camera release failed"),
        }
    }

    fn start_stop(
        &mut self,
        id: ChannelId,
        opening: Opening,
        projection: watch::Sender<CameraStatus>,
    ) {
        let channel = id.clone();
        let task = self.retiring.spawn(async move {
            let session = opening.session;
            let mut states = session.actor.client.projection();
            let observe = async {
                let state = *states
                    .wait_for(|s| {
                        matches!(
                            s,
                            CameraActorProjection::Stopping(_) | CameraActorProjection::Stopped(_)
                        )
                    })
                    .await
                    .expect("camera closed before stop");
                projection.send_modify(|map| {
                    map.insert(channel.clone(), state);
                });
            };
            tokio::join!(stop(&session.actor), observe);
            session.stopping.await.expect("camera dropped stop notice");
            (channel, session.actor)
        });
        self.latest_retirement.insert(id, task.id());
    }

    pub(super) fn remove_channel(
        &mut self,
        id: &ChannelId,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraStatus>,
    ) {
        if let Some(opening) = self.active.remove(id) {
            assert!(store.remove_if_current(id, &opening.session.frames));
            self.start_stop(id.clone(), opening, status.clone());
        }
    }

    pub(super) fn retiring(&self, id: &ChannelId) -> bool {
        self.latest_retirement.contains_key(id)
    }

    pub(super) fn has_stops(&self) -> bool {
        !self.active.is_empty() || !self.retiring.is_empty()
    }

    // Start every request before awaiting any confirmation. Actor communication
    // release is separate from Stopped and is not subject to the stop deadline.
    pub(super) async fn stop_all(&mut self, status: watch::Sender<CameraStatus>) {
        for (id, opening) in std::mem::take(&mut self.active) {
            self.start_stop(id, opening, status.clone());
        }
        while let Some(result) = self.retiring.join_next_with_id().await {
            let (task, stopped) = result.expect("camera stop task failed");
            self.stopped(task, stopped, &status);
        }
    }

    pub(super) async fn finish(self) {
        self.releasing.join_all().await;
    }
}
