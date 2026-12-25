use super::*;

#[derive(Clone)]
pub(super) struct PreviewImage {
    pub handle: image::Handle,
    pub width: u32,
    pub height: u32,
}

impl PreviewImage {
    pub fn dimensions(&self) -> iced::Size<u32> {
        iced::Size::new(self.width, self.height)
    }
}

pub(super) fn frame_image(frame: &Frame) -> (FrameId, image::Handle) {
    let rgb = frame.image();
    (
        frame.frame_id(),
        image::Handle::from_rgba(
            rgb.width().get(),
            rgb.height().get(),
            rgb.pixels()
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], u8::MAX])
                .collect::<Vec<_>>(),
        ),
    )
}

pub(super) fn preview_frame_image(frame: &Frame) -> PreviewImage {
    let rgb = frame.image();
    let source_width = rgb.width().get();
    let source_height = rgb.height().get();
    let (width, height) = fit_preview_dimensions(source_width, source_height);
    let pixels = resize_rgb8_to_rgba(rgb.pixels(), source_width, source_height, width, height);

    PreviewImage {
        handle: image::Handle::from_rgba(width, height, pixels),
        // Fit the original aspect ratio, not the rounded upload dimensions.
        width: source_width,
        height: source_height,
    }
}

pub(super) fn fit_preview_dimensions(width: u32, height: u32) -> (u32, u32) {
    if width <= PREVIEW_MAX_WIDTH && height <= PREVIEW_MAX_HEIGHT {
        return (width, height);
    }

    if u64::from(width) * u64::from(PREVIEW_MAX_HEIGHT)
        >= u64::from(height) * u64::from(PREVIEW_MAX_WIDTH)
    {
        let height = (u64::from(height) * u64::from(PREVIEW_MAX_WIDTH) / u64::from(width)).max(1);
        (
            PREVIEW_MAX_WIDTH,
            u32::try_from(height).expect("fitted preview height exceeds u32"),
        )
    } else {
        let width = (u64::from(width) * u64::from(PREVIEW_MAX_HEIGHT) / u64::from(height)).max(1);
        (
            u32::try_from(width).expect("fitted preview width exceeds u32"),
            PREVIEW_MAX_HEIGHT,
        )
    }
}

pub(super) fn resize_rgb8_to_rgba(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let capacity = usize::try_from(width)
        .expect("preview width exceeds usize")
        .checked_mul(usize::try_from(height).expect("preview height exceeds usize"))
        .and_then(|pixels| pixels.checked_mul(4))
        .expect("preview RGBA buffer size overflow");
    let mut rgba = Vec::with_capacity(capacity);

    for y in 0..height {
        let source_y = u64::from(y) * u64::from(source_height) / u64::from(height);
        for x in 0..width {
            let source_x = u64::from(x) * u64::from(source_width) / u64::from(width);
            let source_offset = (source_y * u64::from(source_width) + source_x)
                .checked_mul(3)
                .and_then(|offset| usize::try_from(offset).ok())
                .expect("source RGB offset overflow");
            let pixel = &source[source_offset..source_offset + 3];
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], u8::MAX]);
        }
    }

    rgba
}

#[derive(Default)]
pub(super) struct LivePreview {
    capture: Option<crate::domain::id::CaptureId>,
    slot: PreviewFrameSlot,
    pub image: Option<PreviewImage>,
}

impl LivePreview {
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(frame: Arc<Frame>) -> Self {
        let mut slot = PreviewFrameSlot::new();
        let image = Some(preview_frame_image(&frame));
        slot.refresh(Some(frame));
        Self {
            slot,
            image,
            capture: None,
        }
    }
    pub fn update(&mut self, capture: crate::domain::id::CaptureId, frame: Option<Arc<Frame>>) {
        if self.capture != Some(capture) {
            *self = Self::default();
        }
        self.capture = Some(capture);
        if self.slot.refresh(frame) != PreviewFrameRefresh::Reused {
            self.image = self.slot.frame().map(|frame| preview_frame_image(frame));
        }
    }
    pub fn identity(&self) -> (Option<crate::domain::id::CaptureId>, Option<(u32, u32)>) {
        (self.capture, self.source_size())
    }
    pub fn source_size(&self) -> Option<(u32, u32)> {
        self.slot
            .frame()
            .map(|frame| (frame.image().width().get(), frame.image().height().get()))
    }
}

pub(super) fn live_image<'a>(
    previews: &'a BTreeMap<ChannelId, LivePreview>,
    id: &ChannelId,
    camera: Option<&crate::app_controller::snapshot::CameraSessionStatus>,
) -> Option<&'a PreviewImage> {
    let preview = previews.get(id)?;
    let camera = camera?;
    if camera.actor != CameraActorProjection::Capturing
        || Some(camera.capture_id) != preview.capture
    {
        return None;
    }
    preview.image.as_ref()
}

pub(super) fn refresh_live(
    previews: &mut BTreeMap<ChannelId, LivePreview>,
    status: &CameraStatus,
    reader: &ChannelFrameReader,
) {
    previews.retain(|id, preview| {
        status.get(id).is_some_and(|s| {
            s.actor == CameraActorProjection::Capturing && Some(s.capture_id) == preview.capture
        })
    });
    for (id, state) in status {
        if state.actor != CameraActorProjection::Capturing {
            continue;
        }
        let Some(frame) = reader.latest_for_channel(id, state.capture_id) else {
            previews.remove(id);
            continue;
        };
        previews
            .entry(id.clone())
            .or_default()
            .update(state.capture_id, Some(frame));
    }
}

pub(super) fn presentation(screen: &Screen) -> Option<&InspectionPresentation> {
    match screen {
        Screen::Edit(screen) => screen.presentation.as_deref(),
        Screen::Production(screen) => screen.presentation.as_deref(),
        _ => None,
    }
}

pub(super) struct PinnedImage {
    pub inspection: InspectionId,
    pub channel: ChannelId,
    pub frame_id: FrameId,
    pub handle: image::Handle,
}

impl PinnedImage {
    pub fn new(presentation: &InspectionPresentation, channel: &ChannelId) -> Option<Self> {
        let (frame_id, handle) = frame_image(presentation.frame_set().get(channel)?);
        Some(Self {
            inspection: presentation.metadata().inspection_id(),
            channel: channel.clone(),
            frame_id,
            handle,
        })
    }

    /// Observation never switches to another channel, even for a single-channel replacement.
    pub fn follow_channel(
        current: &mut Option<Self>,
        presentation: Option<&InspectionPresentation>,
    ) {
        let Some(image) = current else { return };
        if presentation.is_some_and(|p| p.metadata().inspection_id() == image.inspection) {
            return;
        }
        *current = presentation.and_then(|p| Self::new(p, &image.channel));
    }

    pub fn reconcile(current: &mut Option<Self>, presentation: Option<&InspectionPresentation>) {
        let Some(presentation) = presentation else {
            *current = None;
            return;
        };
        if current
            .as_ref()
            .is_some_and(|image| image.inspection == presentation.metadata().inspection_id())
        {
            return;
        }
        let mut channels = presentation.frame_set().channel_ids();
        let channel = if channels.len() == 1 {
            channels.next()
        } else {
            current.as_ref().map(|image| &image.channel)
        };
        *current = channel.and_then(|id| Self::new(presentation, id));
    }
}
