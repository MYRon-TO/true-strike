//! Boundary for publishing and reading the latest immutable frame.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use arc_swap::{ArcSwap, ArcSwapOption};

use crate::domain::{
    frame::Frame,
    id::{CaptureId, CaptureIdGenerator, ChannelId, PairingId},
};

static CAPTURE_IDS: CaptureIdGenerator = CaptureIdGenerator::new();

#[derive(Default)]
struct Published {
    channels: HashMap<ChannelId, CaptureId>,
    captures: HashMap<CaptureId, LatestFrameReader>,
    previews: Option<(PairingId, HashMap<String, CaptureId>)>,
}
type CommittedReaders = Arc<ArcSwap<Published>>;

#[cfg(test)]
pub(crate) struct TestChannelWriter(CommittedReaders, ChannelId);

#[cfg(test)]
impl TestChannelWriter {
    pub(crate) fn publish(&self, frame: Arc<Frame>) {
        let readers = self.0.load();
        let reader = &readers.captures[&readers.channels[&self.1]];
        assert!(!reader.interrupted());
        reader.latest.frame.store(Some(frame));
    }
}

/// Only the session owner can change which channels are visible to consumers.
#[derive(Default)]
pub struct ChannelFrameStore {
    readers: CommittedReaders,
}

impl ChannelFrameStore {
    #[cfg(test)]
    pub(crate) fn test_writer(&self, channel: ChannelId) -> TestChannelWriter {
        TestChannelWriter(self.readers.clone(), channel)
    }

    #[must_use]
    pub fn reader(&self) -> ChannelFrameReader {
        ChannelFrameReader {
            readers: self.readers.clone(),
        }
    }

    /// Atomically publishes the complete committed set, never a partial open batch.
    pub fn commit(&mut self, readers: HashMap<ChannelId, LatestFrameReader>) {
        let channels = readers
            .iter()
            .map(|(key, reader)| (key.clone(), reader.capture_id()))
            .collect();
        let captures = readers
            .into_values()
            .map(|reader| (reader.capture_id(), reader))
            .collect();
        self.publish(channels, captures, None);
    }

    pub(crate) fn publish(
        &mut self,
        channels: HashMap<ChannelId, CaptureId>,
        captures: HashMap<CaptureId, LatestFrameReader>,
        previews: Option<(PairingId, HashMap<String, CaptureId>)>,
    ) {
        self.readers.store(Arc::new(Published {
            channels,
            captures,
            previews,
        }));
    }

    pub fn remove_if_current(&mut self, channel: &ChannelId, session: &LatestFrameReader) -> bool {
        let current = self.readers.load();
        if current.channels.get(channel) != Some(&session.capture_id()) {
            return false;
        }
        let mut channels = current.channels.clone();
        channels.remove(channel);
        let mut captures = current.captures.clone();
        if !channels.values().any(|id| *id == session.capture_id())
            && !current
                .previews
                .as_ref()
                .is_some_and(|(_, p)| p.values().any(|id| *id == session.capture_id()))
        {
            captures.remove(&session.capture_id());
        }
        self.publish(channels, captures, current.previews.clone());
        true
    }
}

#[derive(Clone)]
pub struct ChannelFrameReader {
    readers: CommittedReaders,
}

impl ChannelFrameReader {
    fn read(&self, select: impl FnOnce(&Published) -> Option<CaptureId>) -> Option<Arc<Frame>> {
        let current = self.readers.load();
        let frame = current.captures.get(&select(&current)?)?.latest()?;
        // An old capture can keep publishing after a swap. Pin the mapping through
        // the frame read, then reject a read spanning any publication change.
        Arc::ptr_eq(&current, &self.readers.load()).then_some(frame)
    }

    #[must_use]
    pub fn latest(&self, channel: &ChannelId) -> Option<Arc<Frame>> {
        self.read(|current| current.channels.get(channel).copied())
    }

    #[must_use]
    pub fn latest_for_channel(
        &self,
        channel: &ChannelId,
        capture: CaptureId,
    ) -> Option<Arc<Frame>> {
        self.read(|current| (current.channels.get(channel) == Some(&capture)).then_some(capture))
    }

    #[must_use]
    pub fn latest_for_preview(
        &self,
        pairing: PairingId,
        device: &str,
        capture: CaptureId,
    ) -> Option<Arc<Frame>> {
        self.read(|current| {
            let (id, previews) = current.previews.as_ref()?;
            (*id == pairing && previews.get(device) == Some(&capture)).then_some(capture)
        })
    }

    #[must_use]
    pub fn latest_for_capture(&self, capture: CaptureId) -> Option<Arc<Frame>> {
        self.read(|_| Some(capture))
    }
}

#[derive(Debug)]
struct FramePosition {
    capture_id: CaptureId,
    frame: ArcSwapOption<Frame>,
    invalidation: Mutex<()>,
    interrupted: AtomicBool,
}

type SharedLatestFrame = Arc<FramePosition>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptureInterrupted;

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
    let latest = Arc::new(FramePosition {
        capture_id: CAPTURE_IDS.next(),
        frame: Default::default(),
        invalidation: Mutex::new(()),
        interrupted: AtomicBool::new(false),
    });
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
    pub(crate) fn shutdown(&self) -> LatestFrameShutdown {
        LatestFrameShutdown {
            latest: self.latest.clone(),
        }
    }

    /// Atomically replaces the store's current frame reference.
    pub fn publish(&self, frame: Arc<Frame>) {
        self.latest.frame.store(Some(frame));
    }
}

/// The shutdown-only capability to release the Store's latest Frame reference.
#[derive(Clone, Debug)]
pub struct LatestFrameShutdown {
    latest: SharedLatestFrame,
}

impl LatestFrameShutdown {
    pub(crate) fn capture_id(&self) -> CaptureId {
        self.latest.capture_id
    }
    /// A one-shot position cannot become available again after interruption.
    pub(crate) fn interrupt(&self) {
        let _guard = self.latest.invalidation.lock().unwrap();
        self.latest.interrupted.store(true, Ordering::Release);
        self.clear();
    }

    /// Releases only the Store's current Frame reference.
    pub fn clear(&self) {
        self.latest.frame.store(None);
    }
}

/// A clonable, read-only view of the latest frame.
#[derive(Clone, Debug)]
pub struct LatestFrameReader {
    latest: SharedLatestFrame,
}

impl LatestFrameReader {
    #[must_use]
    pub fn capture_id(&self) -> CaptureId {
        self.latest.capture_id
    }
    pub(crate) fn guard_invalidation(&self) -> MutexGuard<'_, ()> {
        self.latest.invalidation.lock().unwrap()
    }

    pub(crate) fn interrupted(&self) -> bool {
        self.latest.interrupted.load(Ordering::Acquire)
    }

    /// Returns an independent shared reference to the frame current at this read boundary.
    #[must_use]
    pub fn latest(&self) -> Option<Arc<Frame>> {
        self.try_latest().ok().flatten()
    }

    /// Pin once, distinguishing a lost session from one awaiting its first frame.
    pub fn try_latest(&self) -> Result<Option<Arc<Frame>>, CaptureInterrupted> {
        let frame = self.latest.frame.load_full();
        if self.interrupted() {
            Err(CaptureInterrupted)
        } else {
            Ok(frame)
        }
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
    fn read_spanning_swap_rejects_new_frame_from_previous_source() {
        let mut store = ChannelFrameStore::default();
        let reader = store.reader();
        let left = ChannelId::new("left").unwrap();
        let right = ChannelId::new("right").unwrap();
        let (writer, a) = latest_frame_store();
        let (_, b) = latest_frame_store();
        store.commit(HashMap::from([
            (left.clone(), a.clone()),
            (right.clone(), b.clone()),
        ]));
        let late = frame(&FrameIdGenerator::new(), [1, 2, 3]);
        let result = reader.read(|old| {
            let id = old.channels[&left];
            store.commit(HashMap::from([(left.clone(), b), (right.clone(), a)]));
            writer.publish(late.clone());
            Some(id)
        });
        assert!(result.is_none());
        assert!(Arc::ptr_eq(&reader.latest(&right).unwrap(), &late));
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
