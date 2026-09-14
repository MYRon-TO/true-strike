//! Compatibility exports for neutral cancellation capabilities.

pub use crate::execution_contracts::{CancellationObserver, CancellationTrigger};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observers_are_read_only_independent_shared_holders() {
        let (trigger, observer) = CancellationTrigger::new();
        let cloned_observer = observer.clone();

        assert!(!observer.is_cancelled());
        drop(observer);
        assert!(!cloned_observer.is_cancelled());

        trigger.cancel();
        assert!(cloned_observer.is_cancelled());
    }

    #[test]
    fn cancellation_propagates_and_repeated_setting_is_idempotent() {
        let (trigger, observer) = CancellationTrigger::new();

        trigger.cancel();
        trigger.cancel();

        assert!(observer.is_cancelled());
    }
}
