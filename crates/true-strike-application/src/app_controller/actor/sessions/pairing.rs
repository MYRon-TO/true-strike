//! Pairing owns temporary references, never channel assignments.
use super::*;
use crate::camera::adapter::CameraDeviceSummary;

impl PairingSource {
    fn matches(&self, state: &AppState) -> bool {
        match (self, state) {
            (Self::Production(_), AppState::Home(_)) => true,
            (Self::Edit(id), AppState::EditMode(edit)) => *id == edit.mode_session_id,
            _ => false,
        }
    }
}

impl Sessions {
    pub(in crate::app_controller::actor) fn pairing_active(&self) -> bool {
        self.pairing.is_some()
    }

    pub(in crate::app_controller::actor) fn check_begin(
        &self,
        source: &PairingSource,
        state: &AppState,
    ) -> Result<(), PairingInvalid> {
        if self.pairing_active() {
            Err(PairingInvalid::AlreadyActive)
        } else if !source.matches(state) {
            Err(PairingInvalid::SourceMismatch)
        } else {
            Ok(())
        }
    }

    pub(in crate::app_controller::actor) fn begin(
        &mut self,
        id: PairingId,
        source: PairingSource,
        devices: &[CameraDeviceSummary],
        status: &watch::Sender<CameraProjection>,
    ) {
        self.pairing = Some(Pairing {
            id,
            source,
            devices: devices.iter().map(|d| d.device_id.clone()).collect(),
            previews: HashMap::new(),
            interrupted: HashMap::new(),
        });
        status.send_modify(|p| {
            p.pairing = Some(PairingStatus {
                pairing_id: id,
                previews: HashMap::new(),
            })
        });
    }

    pub(in crate::app_controller::actor) fn check_pairing(
        &self,
        id: PairingId,
        state: &AppState,
        device: Option<&str>,
    ) -> Result<(), PairingInvalid> {
        let pairing = self
            .pairing
            .as_ref()
            .filter(|p| p.id == id)
            .ok_or(PairingInvalid::StalePairing)?;
        if !pairing.source.matches(state) {
            return Err(PairingInvalid::SourceMismatch);
        }
        if let Some(device) = device
            && !pairing.devices.contains(device)
            && !self.bindings.values().any(|id| {
                let c = &self.active[id];
                c.device == device && !c.session.frames.interrupted()
            })
        {
            return Err(PairingInvalid::UnknownDevice);
        }
        Ok(())
    }

    pub(in crate::app_controller::actor) fn preview(
        &mut self,
        device: &str,
        opened: Option<CameraSession>,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) -> Option<CaptureId> {
        let id = match opened {
            Some(session) => self.insert(device.to_owned(), session),
            None => *self.active.iter().find(|(_, c)| c.device == device)?.0,
        };
        let pairing = self.pairing.as_mut().unwrap();
        pairing.interrupted.remove(device);
        pairing.previews.insert(device.to_owned(), id);
        self.publish(store);
        status.send_modify(|projection| {
            projection.pairing.as_mut().unwrap().previews.insert(
                device.to_owned(),
                PreviewStatus {
                    capture_id: id,
                    actor: CameraActorProjection::Capturing,
                },
            );
        });
        Some(id)
    }

    // Stop only the selected temporary claims; never infer ownership from a snapshot.
    pub(in crate::app_controller::actor) fn stop_previews(
        &mut self,
        device: Option<&str>,
        store: &mut ChannelFrameStore,
        status: &watch::Sender<CameraProjection>,
    ) -> Stops {
        let mut stops = Stops::new();
        let pairing = self.pairing.as_mut().unwrap();
        let mut previews = HashMap::new();
        for claims in [&mut pairing.previews, &mut pairing.interrupted] {
            if let Some(device) = device {
                if let Some(id) = claims.remove(device) {
                    previews.insert(device.to_owned(), id);
                }
            } else {
                previews.extend(claims.drain());
            }
        }
        for (device, id) in previews {
            if self.bindings.values().any(|bound| *bound == id) {
                continue;
            }
            if self.active.contains_key(&id) {
                self.start_stop(id, status, false, CameraStopReason::Requested);
            }
            if let Some((closing, rx)) = self.closing.get(&device)
                && *closing == id
            {
                stops.insert(device, rx.clone());
            }
        }
        if device.is_none() {
            self.pairing = None;
        }
        self.publish(store);
        status.send_modify(|p| match device {
            None => p.pairing = None,
            Some(device) => {
                p.pairing.as_mut().unwrap().previews.remove(device);
            }
        });
        stops
    }
}
