//! Single-task cooperative cancellation with separate trigger and observation capabilities.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The write-capable endpoint owned by the Inspection Actor.
#[derive(Debug)]
pub struct CancellationTrigger {
    state: Arc<AtomicBool>,
}

/// A cloneable, read-only cancellation endpoint for Worker, Core, and operators.
#[derive(Clone, Debug)]
pub struct CancellationObserver {
    state: Arc<AtomicBool>,
}

impl CancellationTrigger {
    /// Creates one trigger and its initial read-only observer for a single task.
    pub fn new() -> (Self, CancellationObserver) {
        let state = Arc::new(AtomicBool::new(false));
        (
            Self {
                state: Arc::clone(&state),
            },
            CancellationObserver { state },
        )
    }

    /// Irreversibly marks this task as cancelled. Repeated calls are harmless.
    pub fn cancel(&self) {
        self.state.store(true, Ordering::Release);
    }
}

impl CancellationObserver {
    pub fn is_cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire)
    }
}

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
