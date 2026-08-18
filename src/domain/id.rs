//! Process-local, non-reusing identifiers and their generators.

use std::sync::atomic::{AtomicU64, Ordering};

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
                    .fetch_update(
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
identifier!(InspectionId, InspectionIdGenerator);
identifier!(FrameId, FrameIdGenerator);
identifier!(CommandSeq, CommandSeqGenerator);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_generator_starts_at_one_and_increases_independently() {
        let modes = ModeSessionIdGenerator::new();
        let inspections = InspectionIdGenerator::new();
        let frames = FrameIdGenerator::new();
        let commands = CommandSeqGenerator::new();

        assert_eq!(modes.next().get(), 1);
        assert_eq!(modes.next().get(), 2);
        assert_eq!(inspections.next().get(), 1);
        assert_eq!(frames.next().get(), 1);
        assert_eq!(commands.next().get(), 1);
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
