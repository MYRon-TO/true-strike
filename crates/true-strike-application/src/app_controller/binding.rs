//! Device selections for one mode session, independent of camera I/O.

use std::collections::{HashMap, HashSet};

use crate::domain::id::ChannelId;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CameraBinding {
    pub channel_id: ChannelId,
    pub device_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelAssignment {
    pub channel_id: ChannelId,
    pub device_id: Option<String>,
}

impl From<CameraBinding> for ChannelAssignment {
    fn from(binding: CameraBinding) -> Self {
        Self {
            channel_id: binding.channel_id,
            device_id: Some(binding.device_id),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum BindingScope {
    Production,
    Edit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingInvalid {
    pub channel_id: ChannelId,
    pub reason: BindingInvalidReason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingInvalidReason {
    MissingChannel,
    UnknownChannel,
    DuplicateChannel,
    EmptyDeviceId,
    DuplicateDevice,
    UnknownDevice,
    OfflineInProduction,
}

/// Validate the entire request before opening any devices. Return online targets in scheme order.
pub fn validate_bindings(
    channels: &[ChannelId],
    selected: &[ChannelAssignment],
    scope: BindingScope,
    known: &HashSet<String>,
) -> Result<Vec<CameraBinding>, BindingInvalid> {
    use BindingInvalidReason::*;
    let mut by_channel = HashMap::new();
    let mut devices = HashSet::new();
    for binding in selected {
        let invalid = |reason| BindingInvalid {
            channel_id: binding.channel_id.clone(),
            reason,
        };
        if !channels.contains(&binding.channel_id) {
            return Err(invalid(UnknownChannel));
        }
        if by_channel.insert(&binding.channel_id, binding).is_some() {
            return Err(invalid(DuplicateChannel));
        }
        let Some(device) = &binding.device_id else {
            if matches!(scope, BindingScope::Production) {
                return Err(invalid(OfflineInProduction));
            }
            continue;
        };
        if device.trim().is_empty() {
            return Err(invalid(EmptyDeviceId));
        }
        if !devices.insert(device) {
            return Err(invalid(DuplicateDevice));
        }
        if !known.contains(device) {
            return Err(invalid(UnknownDevice));
        }
    }
    let mut result = Vec::new();
    for channel_id in channels {
        let assignment = by_channel.get(channel_id).ok_or_else(|| BindingInvalid {
            channel_id: channel_id.clone(),
            reason: MissingChannel,
        })?;
        if let Some(device_id) = &assignment.device_id {
            result.push(CameraBinding {
                channel_id: channel_id.clone(),
                device_id: device_id.clone(),
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(channel: &str, device: &str) -> CameraBinding {
        CameraBinding {
            channel_id: ChannelId::new(channel).unwrap(),
            device_id: device.into(),
        }
    }

    #[test]
    fn production_pairs_by_id_in_plan_order() {
        let plan = [binding("top", "2"), binding("side", "1")];
        let channels = plan.clone().map(|b| b.channel_id);
        let mut selected = plan.clone();
        selected.reverse();
        let result = validate_bindings(
            &channels,
            &selected.map(Into::into),
            BindingScope::Production,
            &known(),
        )
        .unwrap();
        assert_eq!(result, plan);
    }

    #[test]
    fn production_reports_the_offending_channel_and_reason() {
        use BindingInvalidReason::*;
        let a = binding("a", "1");
        let b = binding("b", "2");
        let channels = [a.channel_id.clone(), b.channel_id.clone()];
        for (selected, channel, reason) in [
            (vec![a.clone()], "b", MissingChannel),
            (vec![a.clone(), b, binding("c", "3")], "c", UnknownChannel),
            (vec![a.clone(), binding("a", "2")], "a", DuplicateChannel),
            (vec![a.clone(), binding("b", "")], "b", EmptyDeviceId),
            (vec![a, binding("b", "1")], "b", DuplicateDevice),
        ] {
            assert_eq!(
                validate_bindings(
                    &channels,
                    &selected.into_iter().map(Into::into).collect::<Vec<_>>(),
                    BindingScope::Production,
                    &known()
                ),
                Err(BindingInvalid {
                    channel_id: ChannelId::new(channel).unwrap(),
                    reason,
                })
            );
        }
    }

    fn known() -> HashSet<String> {
        ["1".into(), "2".into(), "3".into()].into()
    }

    #[test]
    fn only_edit_accepts_explicit_offline_and_both_require_known_devices() {
        let channel = ChannelId::new("a").unwrap();
        let channels = [channel.clone()];
        let offline = [ChannelAssignment {
            channel_id: channel,
            device_id: None,
        }];
        assert_eq!(
            validate_bindings(&channels, &offline, BindingScope::Edit, &known()),
            Ok(vec![])
        );
        assert_eq!(
            validate_bindings(&channels, &offline, BindingScope::Production, &known())
                .unwrap_err()
                .reason,
            BindingInvalidReason::OfflineInProduction
        );
        for scope in [BindingScope::Edit, BindingScope::Production] {
            assert_eq!(
                validate_bindings(&channels, &[], scope, &known())
                    .unwrap_err()
                    .reason,
                BindingInvalidReason::MissingChannel
            );
            assert_eq!(
                validate_bindings(&channels, &[binding("a", "4").into()], scope, &known())
                    .unwrap_err()
                    .reason,
                BindingInvalidReason::UnknownDevice
            );
        }
    }
}
