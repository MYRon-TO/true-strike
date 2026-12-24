use iced::{
    Event, Length, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout,
        renderer::{self, Renderer as _},
        widget::{Tree, tree},
    },
    mouse, window,
};

use super::{GRIP, Message, Panel};
use crate::gui::style;

pub(super) struct Divider {
    pub pair: Option<(Panel, Panel)>,
    pub width: f32,
}

#[derive(Default)]
struct Drag {
    active: Option<((Panel, Panel), f32)>,
}

impl Divider {
    // Only the initial press is hit-tested. Tree state survives view rebuilds;
    // use pointer coordinates, not offsets relative to the moving divider.
    fn handle(
        &self,
        drag: &mut Drag,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        use mouse::Event::*;
        match event {
            Event::Mouse(ButtonPressed(mouse::Button::Left)) => {
                drag.active = self.pair.zip(cursor.position_over(bounds).map(|p| p.x));
                if drag.active.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(CursorMoved { position }) => {
                if let Some(((left, right), last)) = &mut drag.active {
                    let x = cursor.position().unwrap_or(*position).x;
                    let delta = x - *last;
                    *last = x;
                    shell.publish(Message::Resize {
                        left: *left,
                        right: *right,
                        width: self.width,
                        delta,
                    });
                    shell.capture_event();
                }
            }
            Event::Mouse(ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused) => drag.active = None,
            _ => {}
        }
    }
}

impl Widget<Message, Theme, Renderer> for Divider {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Drag>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Drag::default())
    }
    fn diff(&self, tree: &mut Tree) {
        let drag = tree.state.downcast_mut::<Drag>();
        if drag.active.map(|(pair, _)| pair) != self.pair {
            drag.active = None;
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(GRIP.into(), Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, GRIP, Length::Fill)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        self.handle(
            tree.state.downcast_mut(),
            event,
            layout.bounds(),
            cursor,
            shell,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.pair.is_some()
            && (cursor.is_over(layout.bounds())
                || tree.state.downcast_ref::<Drag>().active.is_some())
        {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::None
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let color = if self.mouse_interaction(tree, layout, cursor, viewport, renderer)
            == mouse::Interaction::None
        {
            style::LINE
        } else {
            style::PRIMARY
        };
        let bounds = layout.bounds();
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.center_x().round(),
                    width: 1.0,
                    ..bounds
                },
                ..Default::default()
            },
            color,
        );
    }
}

#[test]
fn captured_motion_outside_grip_stops_at_collapse_or_release() {
    use super::{Panel::*, State, Visibility::*};
    use iced::Point;
    use mouse::Event::*;
    let mut state = State::default();
    let width = state.minimum() + 300.0;
    let mut tree = Tree::empty();
    let mut send = |state: &mut State, event, x| {
        let divider = Divider {
            pair: state.split_before(Observation),
            width,
        };
        tree.diff(&divider as &dyn Widget<Message, Theme, Renderer>);
        let mut messages = vec![];
        let bounds = Rectangle {
            x: state.base_width(Feedback, width),
            y: 0.0,
            width: GRIP,
            height: 400.0,
        };
        divider.handle(
            tree.state.downcast_mut(),
            &Event::Mouse(event),
            bounds,
            mouse::Cursor::Available(Point::new(x, 40.0)),
            &mut Shell::new(&mut messages),
        );
        for message in messages {
            state.update(message);
        }
    };
    let motion = |x| CursorMoved {
        position: Point::new(x, 40.0),
    };
    let press = ButtonPressed(mouse::Button::Left);
    send(&mut state, press, 360.0);
    send(&mut state, motion(320.0), 320.0);
    assert_eq!(state.base_width(Feedback, width), 316.0);
    assert_eq!(state.base_width(Observation, width), 396.0);
    send(&mut state, ButtonReleased(mouse::Button::Left), 310.0);
    send(&mut state, motion(200.0), 200.0);
    assert_eq!(state.base_width(Feedback, width), 316.0);
    send(&mut state, press, 320.0);
    send(&mut state, motion(290.0), 290.0);
    assert_eq!(state.base_width(Feedback, width), 286.0);
    for x in [260.0, 120.0, 0.0, 900.0] {
        send(&mut state, motion(x), x);
        assert_eq!(state.visibility(Feedback), Collapsed);
        assert_eq!(state.visibility(Observation), Expanded);
    }
}
