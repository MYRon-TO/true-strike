//! Boundary for publishing and reading the latest immutable frame.

use std::sync::Arc;

use arc_swap::ArcSwapOption;

use crate::domain::frame::Frame;

type SharedLatestFrame = Arc<ArcSwapOption<Frame>>;

/// Creates an initially empty latest-frame store with separated write and read capabilities.
#[must_use]
pub fn latest_frame_store() -> (LatestFrameWriter, LatestFrameReader) {
    let (writer, reader, _shutdown) = latest_frame_store_with_shutdown();
    (writer, reader)
}

/// Creates a Store and gives its shutdown owner the sole capability to clear it.
#[must_use]
pub fn latest_frame_store_with_shutdown()
-> (LatestFrameWriter, LatestFrameReader, LatestFrameShutdown) {
    let latest = Arc::new(ArcSwapOption::empty());
    (
        LatestFrameWriter {
            latest: Arc::clone(&latest),
        },
        LatestFrameReader {
            latest: Arc::clone(&latest),
        },
        LatestFrameShutdown { latest },
    )
}

/// The unique capability to publish the latest frame.
#[derive(Clone, Debug)]
pub struct LatestFrameWriter {
    latest: SharedLatestFrame,
}

impl LatestFrameWriter {
    /// Atomically replaces the store's current frame reference.
    pub fn publish(&self, frame: Arc<Frame>) {
        self.latest.store(Some(frame));
    }
}

/// The shutdown-only capability to release the Store's latest Frame reference.
#[derive(Clone, Debug)]
pub struct LatestFrameShutdown {
    latest: SharedLatestFrame,
}

impl LatestFrameShutdown {
    /// Releases only the Store's current Frame reference.
    pub fn clear(&self) {
        self.latest.store(None);
    }
}

/// A clonable, read-only view of the latest frame.
#[derive(Clone, Debug)]
pub struct LatestFrameReader {
    latest: SharedLatestFrame,
}

impl LatestFrameReader {
    /// Returns an independent shared reference to the frame current at this read boundary.
    #[must_use]
    pub fn latest(&self) -> Option<Arc<Frame>> {
        self.latest.load_full()
    }
}

/// The outcome of refreshing a local preview frame reference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewFrameRefresh {
    Replaced,
    Reused,
    Cleared,
}

/// A GUI-independent slot that retains at most one frame for preview.
#[derive(Debug, Default)]
pub struct PreviewFrameSlot {
    frame: Option<Arc<Frame>>,
}

impl PreviewFrameSlot {
    #[must_use]
    pub const fn new() -> Self {
        Self { frame: None }
    }

    /// Replaces, reuses, or clears the local reference according to the latest frame id.
    pub fn refresh(&mut self, latest: Option<Arc<Frame>>) -> PreviewFrameRefresh {
        match latest {
            Some(latest)
                if self
                    .frame
                    .as_ref()
                    .is_some_and(|current| current.frame_id() == latest.frame_id()) =>
            {
                PreviewFrameRefresh::Reused
            }
            Some(latest) => {
                self.frame = Some(latest);
                PreviewFrameRefresh::Replaced
            }
            None => {
                self.frame = None;
                PreviewFrameRefresh::Cleared
            }
        }
    }

    #[must_use]
    pub fn frame(&self) -> Option<&Arc<Frame>> {
        self.frame.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};

    fn frame(generator: &FrameIdGenerator, pixel: [u8; 3]) -> Arc<Frame> {
        Arc::new(Frame::new(
            generator.next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, pixel.to_vec()).unwrap(),
        ))
    }

    #[test]
    fn store_is_initially_empty_and_reader_is_clonable() {
        let (_writer, reader) = latest_frame_store();
        let second_reader = reader.clone();

        assert!(reader.latest().is_none());
        assert!(second_reader.latest().is_none());
    }

    #[test]
    fn new_frames_replace_and_rapid_publishes_expose_only_latest() {
        let (writer, reader) = latest_frame_store();
        let generator = FrameIdGenerator::new();
        let first = frame(&generator, [1, 2, 3]);
        let second = frame(&generator, [4, 5, 6]);
        let latest = frame(&generator, [7, 8, 9]);

        writer.publish(first);
        writer.publish(second);
        writer.publish(Arc::clone(&latest));

        let observed = reader.latest().unwrap();
        assert!(Arc::ptr_eq(&observed, &latest));
        assert_eq!(observed.image().pixels(), &[7, 8, 9]);
    }

    #[test]
    fn replacement_does_not_change_an_old_consumer_reference() {
        let (writer, reader) = latest_frame_store();
        let generator = FrameIdGenerator::new();
        let first = frame(&generator, [1, 2, 3]);
        writer.publish(first);
        let pinned = reader.latest().unwrap();

        writer.publish(frame(&generator, [4, 5, 6]));

        assert_eq!(pinned.image().pixels(), &[1, 2, 3]);
        assert_ne!(pinned.frame_id(), reader.latest().unwrap().frame_id());
    }

    #[test]
    fn clear_releases_only_the_store_reference() {
        let (writer, reader, shutdown) = latest_frame_store_with_shutdown();
        let generator = FrameIdGenerator::new();
        let frame = frame(&generator, [1, 2, 3]);
        let weak = Arc::downgrade(&frame);
        writer.publish(Arc::clone(&frame));
        assert_eq!(Arc::strong_count(&frame), 2);

        shutdown.clear();

        assert!(reader.latest().is_none());
        assert_eq!(Arc::strong_count(&frame), 1);
        assert!(weak.upgrade().is_some());
    }

    #[test]
    fn store_and_preview_each_retain_at_most_one_frame() {
        let (writer, reader, shutdown) = latest_frame_store_with_shutdown();
        let generator = FrameIdGenerator::new();
        let first = frame(&generator, [1, 2, 3]);
        let first_weak = Arc::downgrade(&first);
        writer.publish(first);
        let mut preview = PreviewFrameSlot::new();
        preview.refresh(reader.latest());

        let second = frame(&generator, [4, 5, 6]);
        let second_weak = Arc::downgrade(&second);
        writer.publish(second);
        assert!(
            first_weak.upgrade().is_some(),
            "preview retains the old frame"
        );
        preview.refresh(reader.latest());
        assert!(
            first_weak.upgrade().is_none(),
            "replacement releases the old frame"
        );

        shutdown.clear();
        assert!(
            second_weak.upgrade().is_some(),
            "preview remains independent of Store clear"
        );
        preview.refresh(None);
        assert!(
            second_weak.upgrade().is_none(),
            "preview clear releases its sole frame"
        );
    }

    #[test]
    fn preview_slot_replaces_reuses_and_clears_its_single_reference() {
        let generator = FrameIdGenerator::new();
        let first = frame(&generator, [1, 2, 3]);
        let same_frame_id = Arc::clone(&first);
        let second = frame(&generator, [4, 5, 6]);
        let mut slot = PreviewFrameSlot::new();

        assert_eq!(
            slot.refresh(Some(Arc::clone(&first))),
            PreviewFrameRefresh::Replaced
        );
        let retained = Arc::clone(slot.frame().unwrap());
        assert_eq!(
            slot.refresh(Some(same_frame_id)),
            PreviewFrameRefresh::Reused
        );
        assert!(Arc::ptr_eq(slot.frame().unwrap(), &retained));

        assert_eq!(
            slot.refresh(Some(Arc::clone(&second))),
            PreviewFrameRefresh::Replaced
        );
        assert!(Arc::ptr_eq(slot.frame().unwrap(), &second));
        assert_eq!(slot.refresh(None), PreviewFrameRefresh::Cleared);
        assert!(slot.frame().is_none());
    }
}
