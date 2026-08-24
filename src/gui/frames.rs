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
                .chunks_exact(3)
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
        width,
        height,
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

pub(super) fn presentation_image(
    presentation: &InspectionPresentation,
) -> (FrameId, image::Handle) {
    frame_image(presentation.frame())
}
