//! Device selections for one mode session, independent of camera I/O.

use std::collections::{HashMap, HashSet};

use crate::domain::id::ChannelId;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CameraBinding {
    pub channel_id: ChannelId,
    pub device_id: String,
}

#[derive(Clone, Copy, Debug)]
pub enum BindingScope<'a> {
    Production,
    Edit { active: &'a [CameraBinding] },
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
    ActiveConflict,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ValidatedBindings {
    pub to_open: Vec<CameraBinding>,
    pub reused: Vec<CameraBinding>,
}

/// Validate the entire request against the ordered, unique plan or draft IDs.
/// Both result lists follow that order and omit unrequested edit channels.
pub fn validate_bindings(
    channels: &[ChannelId],
    selected: &[CameraBinding],
    scope: BindingScope<'_>,
) -> Result<ValidatedBindings, BindingInvalid> {
    use BindingInvalidReason::*;

    let active = match scope {
        BindingScope::Production => &[][..],
        BindingScope::Edit { active } => active,
    };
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
        if binding.device_id.is_empty() {
            return Err(invalid(EmptyDeviceId));
        }
        if !devices.insert(&binding.device_id) {
            return Err(invalid(DuplicateDevice));
        }
        if active.iter().any(|current| {
            current != binding
                && (current.channel_id == binding.channel_id
                    || current.device_id == binding.device_id)
        }) {
            return Err(invalid(ActiveConflict));
        }
    }

    let mut result = ValidatedBindings::default();
    for channel_id in channels {
        match by_channel.get(channel_id).copied() {
            Some(binding) if active.contains(binding) => result.reused.push(binding.clone()),
            Some(binding) => result.to_open.push(binding.clone()),
            None if matches!(scope, BindingScope::Production) => {
                return Err(BindingInvalid {
                    channel_id: channel_id.clone(),
                    reason: MissingChannel,
                });
            }
            None => {}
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
        let result = validate_bindings(&channels, &selected, BindingScope::Production).unwrap();
        assert_eq!(result.to_open, plan);
        assert!(result.reused.is_empty());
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
                validate_bindings(&channels, &selected, BindingScope::Production),
                Err(BindingInvalid {
                    channel_id: ChannelId::new(channel).unwrap(),
                    reason,
                })
            );
        }
    }

    #[test]
    fn edit_partitions_only_requested_channels_in_draft_order() {
        let [a, b, c, d] = [
            binding("a", "1"),
            binding("b", "2"),
            binding("c", "3"),
            binding("d", "4"),
        ];
        let channels = [&a, &b, &c, &d].map(|b| b.channel_id.clone());
        let active = [b.clone(), d];
        let selected = [c.clone(), b.clone(), a.clone()];
        let result =
            validate_bindings(&channels, &selected, BindingScope::Edit { active: &active })
                .unwrap();
        assert_eq!(result.to_open, [a, c]);
        assert_eq!(result.reused, [b]);
    }

    #[test]
    fn edit_rejects_reassignment_and_device_takeover_without_changing_active_bindings() {
        let active = [binding("a", "1")];
        let channels = ["a", "b", "c"].map(|id| ChannelId::new(id).unwrap());
        for conflict in [binding("a", "2"), binding("b", "1")] {
            let channel_id = conflict.channel_id.clone();
            assert_eq!(
                validate_bindings(
                    &channels,
                    &[binding("c", "3"), conflict],
                    BindingScope::Edit { active: &active }
                ),
                Err(BindingInvalid {
                    channel_id,
                    reason: BindingInvalidReason::ActiveConflict
                })
            );
            assert_eq!(active, [binding("a", "1")]);
        }
    }
}
