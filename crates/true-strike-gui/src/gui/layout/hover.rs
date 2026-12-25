//! Passive stack layers: observe before controls can capture an event, never consume it.
use super::{GRIP, Message, Panel, State};
use iced::{
    Event, Fill, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse,
    time::{Duration, Instant},
    window,
};

const DELAY: Duration = Duration::from_millis(450);

pub(super) fn bounds(anchor: Point, size: Size) -> Rectangle {
    let width = size.width.min(480.);
    let height = size.height.min(640.);
    Rectangle {
        x: (anchor.x - 24.).clamp(0., size.width - width),
        y: (anchor.y - 24.).clamp(0., size.height - height),
        width,
        height,
    }
}

pub(super) enum Watch<'a> {
    Rails(&'a State),
    Popup,
}

#[derive(Default)]
struct Hover {
    pressed: bool,
    pending: Option<(Panel, Rectangle, Instant, State)>,
}

impl State {
    fn rail_at(&self, mut x: f32, width: f32) -> Option<Panel> {
        for panel in self.base_panels() {
            let w = self.base_width(panel, width);
            if x < w {
                return (x >= 0. && self.can_peek(panel)).then_some(panel);
            }
            x -= w + GRIP;
        }
        None
    }
}

impl<R: renderer::Renderer> Widget<Message, Theme, R> for Watch<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hover>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Hover::default())
    }
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &R, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &R,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        use mouse::Event::*;
        use window::Event::*;
        let hover = tree.state.downcast_mut::<Hover>();
        if matches!(
            event,
            Event::Mouse(CursorLeft) | Event::Window(Unfocused | Resized(_) | Rescaled(_))
        ) {
            *hover = Hover::default();
            if matches!(self, Self::Popup) {
                shell.publish(Message::Dismiss);
            }
            return;
        }
        let area = layout.bounds();
        let Self::Rails(state) = self else {
            if matches!(
                event,
                Event::Mouse(CursorMoved { .. } | ButtonPressed(_) | WheelScrolled { .. })
            ) && !cursor.land().is_over(area)
            {
                shell.publish(Message::Dismiss);
            }
            return;
        };
        match event {
            Event::Mouse(ButtonPressed(mouse::Button::Left)) => hover.pressed = true,
            Event::Mouse(ButtonReleased(mouse::Button::Left)) => hover.pressed = false,
            Event::Window(RedrawRequested(_)) if hover.pending.is_none() => return,
            Event::Mouse(CursorMoved { .. }) | Event::Window(RedrawRequested(_))
                if !hover.pressed =>
            {
                let pending = hover.pending.take();
                // Scrollable translates both the cursor and viewport, not the raw event.
                let Some(anchor) = cursor.position_in(*viewport) else {
                    return;
                };
                if state.peek.is_some_and(|(_, rect)| rect.contains(anchor)) {
                    return;
                }
                let Some(panel) = cursor
                    .position_in(area)
                    .and_then(|p| state.rail_at(p.x, viewport.width))
                else {
                    return;
                };
                // Popup published Dismiss on this same move; compare only the underlying layout.
                let mut base = (*state).clone();
                base.peek = None;
                let due = match pending {
                    Some((old, frame, due, original))
                        if old == panel && frame == *viewport && original == base =>
                    {
                        due
                    }
                    _ if matches!(event, Event::Mouse(_)) => Instant::now() + DELAY,
                    _ => return,
                };
                if matches!(event, Event::Window(RedrawRequested(now)) if *now >= due) {
                    shell.publish(Message::Peek(panel, anchor, viewport.size()));
                } else {
                    hover.pending = Some((panel, *viewport, due, base));
                    shell.request_redraw_at(due);
                }
                return;
            }
            Event::Touch(_) | Event::Mouse(_) => {}
            _ => return,
        }
        hover.pending = None;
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
