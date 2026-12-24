//! Process-local, non-reusing identifiers and their generators.

use std::sync::atomic::{AtomicU64, Ordering};

/// A configuration identifier does not match `[a-z][a-z0-9_]{0,63}`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidTextIdentifier;

fn is_valid_text_identifier(value: &str) -> bool {
    let bytes = value.as_bytes();
    matches!(bytes, [first, rest @ ..]
        if bytes.len() <= 64
            && first.is_ascii_lowercase()
            && rest
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_'))
}

macro_rules! text_identifier {
    ($id:ident) => {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $id(String);

        impl $id {
            pub fn new(value: impl Into<String>) -> Result<Self, InvalidTextIdentifier> {
                let value = value.into();
                if !is_valid_text_identifier(&value) {
                    return Err(InvalidTextIdentifier);
                }
                Ok(Self(value))
            }

            /// Materializes a decoded lexeme without changing it.
            ///
            /// Callers must run domain validation with [`Self::is_valid`] before accepting
            /// the value into a validated configuration.
            pub fn from_unchecked_lexeme(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn is_valid(&self) -> bool {
                is_valid_text_identifier(&self.0)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

macro_rules! identifier {
    ($id:ident, $generator:ident) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd)]
        pub struct $id(u64);

        impl $id {
            pub const fn get(self) -> u64 {
                self.0
            }
        }

        #[derive(Debug)]
        pub struct $generator {
            next: AtomicU64,
        }

        impl Default for $generator {
            fn default() -> Self {
                Self::new()
            }
        }

        impl $generator {
            pub const fn new() -> Self {
                Self {
                    next: AtomicU64::new(1),
                }
            }

            pub fn next(&self) -> $id {
                let value = self
                    .next
                    .try_update(
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                        |current| match current {
                            0 => None,
                            u64::MAX => Some(0),
                            _ => Some(current + 1),
                        },
                    )
                    .unwrap_or_else(|_| panic!(concat!(stringify!($id), " space exhausted")));
                $id(value)
            }

            #[cfg(test)]
            const fn with_next_for_test(next: u64) -> Self {
                assert!(next != 0, "identifiers start at one");
                Self {
                    next: AtomicU64::new(next),
                }
            }
        }
    };
}

identifier!(ModeSessionId, ModeSessionIdGenerator);
identifier!(CaptureId, CaptureIdGenerator);
identifier!(PairingId, PairingIdGenerator);
identifier!(InspectionId, InspectionIdGenerator);
identifier!(FrameId, FrameIdGenerator);
identifier!(CommandSeq, CommandSeqGenerator);

text_identifier!(SchemeId);
text_identifier!(ChannelId);
text_identifier!(StageId);
text_identifier!(OperatorId);
text_identifier!(DecisionFieldId);
text_identifier!(ParameterFieldId);
text_identifier!(StageOutputFieldId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_generator_starts_at_one_and_increases_independently() {
        let modes = ModeSessionIdGenerator::new();
        assert_eq!(CaptureIdGenerator::with_next_for_test(2).next().get(), 2);
        assert_eq!(PairingIdGenerator::with_next_for_test(3).next().get(), 3);
        let inspections = InspectionIdGenerator::new();
        let frames = FrameIdGenerator::new();
        let commands = CommandSeqGenerator::new();

        assert_eq!(modes.next().get(), 1);
        assert_eq!(modes.next().get(), 2);
        assert_eq!(inspections.next().get(), 1);
        assert_eq!(frames.next().get(), 1);
        assert_eq!(commands.next().get(), 1);
    }

    #[test]
    fn channel_id_requires_a_valid_configuration_identifier() {
        assert!(ChannelId::new("a").is_ok());
        assert!(ChannelId::new(format!("a_{}", "0".repeat(62))).is_ok());
        assert_eq!(ChannelId::new("a".repeat(65)), Err(InvalidTextIdentifier));
        for invalid in ["", "_left", "1left", "Left", "left-right", "left右"] {
            assert_eq!(ChannelId::new(invalid), Err(InvalidTextIdentifier));
        }
    }

    #[test]
    fn text_identifiers_accept_boundaries_and_preserve_input() {
        let shortest = SchemeId::new("a").unwrap();
        let longest_text = format!("a{}", "0".repeat(63));
        let longest = StageId::new(longest_text.clone()).unwrap();

        assert_eq!(shortest.as_str(), "a");
        assert_eq!(longest.as_str(), longest_text);
    }

    #[test]
    fn text_identifiers_reject_invalid_lexemes() {
        assert_eq!(OperatorId::new("0operator"), Err(InvalidTextIdentifier));
        assert_eq!(DecisionFieldId::new("Field"), Err(InvalidTextIdentifier));
        assert_eq!(
            ParameterFieldId::new("field-name"),
            Err(InvalidTextIdentifier)
        );
        assert_eq!(
            StageOutputFieldId::new(format!("a{}", "0".repeat(64))),
            Err(InvalidTextIdentifier)
        );
        assert_eq!(SchemeId::new(""), Err(InvalidTextIdentifier));
    }

    #[test]
    fn unchecked_lexemes_preserve_input_for_later_validation() {
        let value = SchemeId::from_unchecked_lexeme(" Invalid ");
        assert_eq!(value.as_str(), " Invalid ");
        assert!(!value.is_valid());
        assert_eq!(SchemeId::new(value.as_str()), Err(InvalidTextIdentifier));
    }

    #[test]
    fn configuration_identifier_types_are_distinct() {
        use std::any::TypeId;

        assert_ne!(TypeId::of::<SchemeId>(), TypeId::of::<StageId>());
        assert_ne!(TypeId::of::<StageId>(), TypeId::of::<OperatorId>());
        assert_ne!(
            TypeId::of::<DecisionFieldId>(),
            TypeId::of::<ParameterFieldId>()
        );
        assert_ne!(
            TypeId::of::<ParameterFieldId>(),
            TypeId::of::<StageOutputFieldId>()
        );
    }

    macro_rules! exhaustion_test {
        ($name:ident, $generator:ident) => {
            #[test]
            fn $name() {
                let generator = $generator::with_next_for_test(u64::MAX);
                assert_eq!(generator.next().get(), u64::MAX);
                assert!(std::panic::catch_unwind(|| generator.next()).is_err());
            }
        };
    }

    exhaustion_test!(mode_session_id_exhaustion_is_fatal, ModeSessionIdGenerator);
    exhaustion_test!(inspection_id_exhaustion_is_fatal, InspectionIdGenerator);
    exhaustion_test!(frame_id_exhaustion_is_fatal, FrameIdGenerator);
    exhaustion_test!(command_seq_exhaustion_is_fatal, CommandSeqGenerator);
}
