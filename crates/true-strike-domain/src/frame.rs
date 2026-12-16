//! Immutable canonical RGB8 images and captured frames.

use std::{collections::BTreeMap, num::NonZeroU32, sync::Arc};

use super::{
    id::{ChannelId, FrameId},
    limits::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH},
    time::UtcTimestamp,
};

const RGB_CHANNELS: u64 = 3;

/// A tightly packed, row-major RGB8 image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rgb8Image {
    width: NonZeroU32,
    height: NonZeroU32,
    pixels: Arc<[u8]>,
}

impl Rgb8Image {
    /// Validates and takes ownership of tightly packed RGB8 bytes.
    pub fn try_from_packed_bytes(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<Self, Rgb8ImageError> {
        let width = NonZeroU32::new(width).ok_or(Rgb8ImageError::ZeroWidth)?;
        let height = NonZeroU32::new(height).ok_or(Rgb8ImageError::ZeroHeight)?;
        if u64::from(width.get()) > MAX_FRAME_WIDTH {
            return Err(Rgb8ImageError::WidthExceedsMaximum);
        }
        if u64::from(height.get()) > MAX_FRAME_HEIGHT {
            return Err(Rgb8ImageError::HeightExceedsMaximum);
        }

        let expected =
            checked_rgb_byte_length(u64::from(width.get()), u64::from(height.get()), usize::MAX)?;
        if pixels.len() != expected {
            return Err(Rgb8ImageError::PixelLengthMismatch {
                expected,
                actual: pixels.len(),
            });
        }

        Ok(Self {
            width,
            height,
            pixels: pixels.into(),
        })
    }

    #[must_use]
    pub const fn width(&self) -> NonZeroU32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> NonZeroU32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Returns the RGB channels at `(x, y)`, or `None` for an out-of-bounds coordinate.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width.get() || y >= self.height.get() {
            return None;
        }
        let pixel_index = u64::from(y)
            .checked_mul(u64::from(self.width.get()))
            .and_then(|row| row.checked_add(u64::from(x)))
            .expect("validated Rgb8Image coordinate offset overflowed");
        let base = pixel_index
            .checked_mul(RGB_CHANNELS)
            .and_then(|offset| usize::try_from(offset).ok())
            .expect("validated Rgb8Image byte offset exceeded platform index range");
        Some([
            self.pixels[base],
            self.pixels[base + 1],
            self.pixels[base + 2],
        ])
    }
}

fn checked_rgb_byte_length(
    width: u64,
    height: u64,
    platform_index_max: usize,
) -> Result<usize, Rgb8ImageError> {
    let pixels = width
        .checked_mul(height)
        .ok_or(Rgb8ImageError::PixelCountOverflow)?;
    let bytes = pixels
        .checked_mul(RGB_CHANNELS)
        .ok_or(Rgb8ImageError::ByteLengthOverflow)?;
    let bytes = usize::try_from(bytes).map_err(|_| Rgb8ImageError::PlatformIndexOverflow)?;
    if bytes > platform_index_max {
        return Err(Rgb8ImageError::PlatformIndexOverflow);
    }
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rgb8ImageError {
    ZeroWidth,
    ZeroHeight,
    WidthExceedsMaximum,
    HeightExceedsMaximum,
    PixelCountOverflow,
    ByteLengthOverflow,
    PlatformIndexOverflow,
    PixelLengthMismatch { expected: usize, actual: usize },
}

/// A captured canonical image and its identity and business timestamp.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    frame_id: FrameId,
    captured_at: UtcTimestamp,
    image: Rgb8Image,
}

impl Frame {
    #[must_use]
    pub const fn new(frame_id: FrameId, captured_at: UtcTimestamp, image: Rgb8Image) -> Self {
        Self {
            frame_id,
            captured_at,
            image,
        }
    }

    #[must_use]
    pub const fn frame_id(&self) -> FrameId {
        self.frame_id
    }

    #[must_use]
    pub const fn captured_at(&self) -> UtcTimestamp {
        self.captured_at
    }

    #[must_use]
    pub const fn image(&self) -> &Rgb8Image {
        &self.image
    }
}

/// Immutable channel bindings. The inspection request determines the required channels.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameSet {
    frames: BTreeMap<ChannelId, Arc<Frame>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicateChannelId(pub ChannelId);

impl FrameSet {
    pub fn new(
        entries: impl IntoIterator<Item = (ChannelId, Arc<Frame>)>,
    ) -> Result<Self, DuplicateChannelId> {
        use std::collections::btree_map::Entry;

        let mut frames = BTreeMap::new();
        for (channel, frame) in entries {
            match frames.entry(channel) {
                Entry::Vacant(entry) => {
                    entry.insert(frame);
                }
                Entry::Occupied(entry) => return Err(DuplicateChannelId(entry.key().clone())),
            }
        }
        Ok(Self { frames })
    }

    #[must_use]
    pub fn get(&self, channel: &ChannelId) -> Option<&Arc<Frame>> {
        self.frames.get(channel)
    }

    /// Key iteration does not define inspection plan order.
    pub fn channel_ids(&self) -> impl ExactSizeIterator<Item = &ChannelId> {
        self.frames.keys()
    }

    #[must_use]
    pub fn frame_ids(&self) -> BTreeMap<ChannelId, FrameId> {
        self.frames
            .iter()
            .map(|(channel, frame)| (channel.clone(), frame.frame_id()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::FrameIdGenerator;

    fn frame(id: FrameId, value: u8) -> Arc<Frame> {
        Arc::new(Frame::new(
            id,
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![value; 3]).unwrap(),
        ))
    }

    #[test]
    fn frame_set_pins_images_and_ids_by_channel() {
        let ids = FrameIdGenerator::new();
        let left = ChannelId::new("left").unwrap();
        let right = ChannelId::new("right").unwrap();
        let left_id = ids.next();
        let right_id = ids.next();
        let mut latest = frame(left_id, 1);
        let set = FrameSet::new([
            (right.clone(), frame(right_id, 2)),
            (left.clone(), Arc::clone(&latest)),
        ])
        .unwrap();
        latest = frame(ids.next(), 3);

        assert_ne!(set.get(&left).unwrap().frame_id(), latest.frame_id());
        assert_eq!(set.get(&left).unwrap().image().pixels(), &[1; 3]);
        assert_eq!(set.get(&right).unwrap().image().pixels(), &[2; 3]);
        assert_eq!(
            set.frame_ids(),
            BTreeMap::from([(left, left_id), (right, right_id)])
        );
    }

    #[test]
    fn frame_set_rejects_duplicate_channels() {
        let ids = FrameIdGenerator::new();
        let channel = ChannelId::new("left").unwrap();
        assert_eq!(
            FrameSet::new([
                (channel.clone(), frame(ids.next(), 1)),
                (channel.clone(), frame(ids.next(), 2)),
            ]),
            Err(DuplicateChannelId(channel))
        );
    }

    #[test]
    fn rejects_zero_and_over_limit_dimensions() {
        assert_eq!(
            Rgb8Image::try_from_packed_bytes(0, 1, vec![]),
            Err(Rgb8ImageError::ZeroWidth)
        );
        assert_eq!(
            Rgb8Image::try_from_packed_bytes(1, 0, vec![]),
            Err(Rgb8ImageError::ZeroHeight)
        );
        assert_eq!(
            Rgb8Image::try_from_packed_bytes(MAX_FRAME_WIDTH as u32 + 1, 1, vec![]),
            Err(Rgb8ImageError::WidthExceedsMaximum)
        );
        assert_eq!(
            Rgb8Image::try_from_packed_bytes(1, MAX_FRAME_HEIGHT as u32 + 1, vec![]),
            Err(Rgb8ImageError::HeightExceedsMaximum)
        );
    }

    #[test]
    fn rejects_non_compact_byte_length() {
        assert_eq!(
            Rgb8Image::try_from_packed_bytes(2, 1, vec![0; 5]),
            Err(Rgb8ImageError::PixelLengthMismatch {
                expected: 6,
                actual: 5
            })
        );
    }

    #[test]
    fn arithmetic_boundaries_are_checked() {
        assert_eq!(
            checked_rgb_byte_length(u64::MAX, 2, usize::MAX),
            Err(Rgb8ImageError::PixelCountOverflow)
        );
        assert_eq!(
            checked_rgb_byte_length(u64::MAX / 2, 1, usize::MAX),
            Err(Rgb8ImageError::ByteLengthOverflow)
        );
        assert_eq!(
            checked_rgb_byte_length(10, 10, 299),
            Err(Rgb8ImageError::PlatformIndexOverflow)
        );
    }

    #[test]
    fn reads_row_major_interleaved_rgb_and_checks_bounds() {
        let image =
            Rgb8Image::try_from_packed_bytes(2, 2, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
                .unwrap();
        assert_eq!(image.pixel(0, 0), Some([1, 2, 3]));
        assert_eq!(image.pixel(1, 1), Some([10, 11, 12]));
        assert_eq!(image.pixel(2, 0), None);
        assert_eq!(image.pixel(0, 2), None);
    }

    #[test]
    fn sharing_exposes_only_immutable_pixels() {
        let image = Arc::new(Rgb8Image::try_from_packed_bytes(1, 1, vec![8, 9, 10]).unwrap());
        let shared = Arc::clone(&image);
        assert_eq!(shared.pixels(), &[8, 9, 10]);
        assert_eq!(image.pixel(0, 0), Some([8, 9, 10]));
    }
}
