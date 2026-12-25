use iced::{
    Element, Event, Fill, Length, Rectangle, Size, Theme,
    advanced::{Clipboard, Layout, Shell, Widget, layout, renderer, widget::Tree},
    mouse, touch,
    widget::{opaque, stack},
};

/// Stack visits the front child first and forwards its own popups. `opaque`
/// handles mouse presses; the backstop only sees events the child declined.
pub(in crate::gui) fn shield<'a, M: 'a, R: renderer::Renderer + 'a>(
    content: impl Into<Element<'a, M, Theme, R>>,
    width: impl Into<Length>,
) -> Element<'a, M, Theme, R> {
    stack![Element::new(Backstop), opaque(content)]
        .width(width)
        .height(Fill)
        .into()
}

struct Backstop;

fn blocks(event: &Event, cursor: mouse::Cursor, bounds: Rectangle) -> bool {
    match event {
        Event::Touch(touch::Event::FingerPressed { position, .. }) => bounds.contains(*position),
        // Stack levitates the cursor below an opaque child.
        Event::Mouse(mouse::Event::WheelScrolled { .. }) => cursor.land().is_over(bounds),
        _ => false,
    }
}

impl<M, R: renderer::Renderer> Widget<M, Theme, R> for Backstop {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &R, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &R,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _: &Rectangle,
    ) {
        if blocks(event, cursor, layout.bounds()) {
            shell.capture_event();
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut R,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}
