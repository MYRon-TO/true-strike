use iced::{
    Event, Length, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout,
        renderer::{self, Renderer as _},
        widget::{Tree, tree},
    },
    mouse, touch, window,
};

use super::{Message, Panel};
use crate::gui::style;

pub(super) struct Divider {
    pub pair: Option<(Panel, Panel)>,
    pub width: f32,
    pub grip: f32,
    pub scrollable: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Mouse,
    Finger(touch::Finger),
}

struct Drag {
    pair: (Panel, Panel),
    pointer: Pointer,
    last: f32,
}

type Capture = Option<Drag>;

impl Divider {
    // Only the initial press is hit-tested. Tree state survives view rebuilds;
    // use pointer coordinates, not offsets relative to the moving divider.
    fn handle(
        &self,
        drag: &mut Capture,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        use mouse::Event::*;
        use touch::Event::*;
        let (pointer, x) = match *event {
            Event::Mouse(ButtonPressed(mouse::Button::Left)) if drag.is_none() => {
                if let (Some(pair), Some(p)) = (self.pair, cursor.position_over(bounds)) {
                    *drag = Some(Drag {
                        pair,
                        pointer: Pointer::Mouse,
                        last: p.x,
                    });
                    shell.capture_event();
                }
                return;
            }
            Event::Touch(FingerPressed { id, position }) if drag.is_none() => {
                // Scrollable translates the cursor but not the event coordinates.
                let hit = if self.scrollable {
                    cursor.position().unwrap_or(position)
                } else {
                    position
                };
                if let Some(pair) = self.pair
                    && bounds.contains(hit)
                {
                    *drag = Some(Drag {
                        pair,
                        pointer: Pointer::Finger(id),
                        last: position.x,
                    });
                    shell.capture_event();
                }
                return;
            }
            Event::Mouse(CursorMoved { position }) => (
                Pointer::Mouse,
                Some(cursor.position().unwrap_or(position).x),
            ),
            Event::Touch(FingerMoved { id, position }) => (Pointer::Finger(id), Some(position.x)),
            Event::Mouse(ButtonReleased(mouse::Button::Left) | CursorLeft) => {
                (Pointer::Mouse, None)
            }
            Event::Touch(FingerLifted { id, .. } | FingerLost { id, .. }) => {
                (Pointer::Finger(id), None)
            }
            Event::Window(window::Event::Unfocused) => {
                *drag = None;
                return;
            }
            _ => return,
        };
        let Some(active) = drag.as_mut().filter(|d| d.pointer == pointer) else {
            return;
        };
        if let Some(x) = x {
            let (left, right) = active.pair;
            shell.publish(Message::Resize {
                left,
                right,
                width: self.width,
                delta: x - active.last,
            });
            active.last = x;
            shell.capture_event();
        } else {
            *drag = None;
        }
    }
}

impl Widget<Message, Theme, Renderer> for Divider {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Capture>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Capture::None)
    }
    fn diff(&self, tree: &mut Tree) {
        let drag = tree.state.downcast_mut::<Capture>();
        if drag.as_ref().map(|active| active.pair) != self.pair {
            *drag = None;
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(self.grip.into(), Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.grip, Length::Fill)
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
            && (cursor.is_over(layout.bounds()) || tree.state.downcast_ref::<Capture>().is_some())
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
        let width = state.minimum() + 300.0;
        let divider = Divider {
            pair: state.split_before(Observation),
            grip: state.target(),
            scrollable: false,
            width,
        };
        tree.diff(&divider as &dyn Widget<Message, Theme, Renderer>);
        let mut messages = vec![];
        let bounds = Rectangle {
            x: state.base_width(Feedback, width),
            y: 0.0,
            width: state.target(),
            height: 400.0,
        };
        divider.handle(
            tree.state.downcast_mut(),
            &event,
            bounds,
            if matches!(event, Event::Touch(_)) {
                mouse::Cursor::Unavailable
            } else {
                mouse::Cursor::Available(Point::new(x, 40.0))
            },
            &mut Shell::new(&mut messages),
        );
        for message in messages {
            state.update(message);
        }
    };
    let motion = |x| {
        Event::Mouse(CursorMoved {
            position: Point::new(x, 40.0),
        })
    };
    let press = || Event::Mouse(ButtonPressed(mouse::Button::Left));
    send(&mut state, press(), 386.0);
    send(&mut state, Event::Mouse(CursorLeft), 0.0);
    send(&mut state, motion(200.0), 200.0);
    assert_eq!(state.base_width(Feedback, width), 356.0);
    send(&mut state, press(), 360.0);
    send(&mut state, motion(320.0), 320.0);
    assert_eq!(state.base_width(Feedback, width), 316.0);
    assert_eq!(state.base_width(Observation, width), 396.0);
    send(
        &mut state,
        Event::Mouse(ButtonReleased(mouse::Button::Left)),
        310.0,
    );
    send(&mut state, motion(200.0), 200.0);
    assert_eq!(state.base_width(Feedback, width), 316.0);
    send(&mut state, press(), 320.0);
    send(&mut state, motion(290.0), 290.0);
    assert_eq!(state.base_width(Feedback, width), 286.0);
    for x in [260.0, 120.0, 0.0, 900.0] {
        send(&mut state, motion(x), x);
        assert_eq!(state.visibility(Feedback), Collapsed);
        assert_eq!(state.visibility(Observation), Expanded);
    }

    use touch::Event::*;
    let id = touch::Finger(1);
    let other = touch::Finger(2);
    for lost in [false, true] {
        let mut state = State::default();
        state.set_touch_mode(true);
        let width = state.minimum() + 300.0;
        let start = state.base_width(Feedback, width);
        let position = Point::new(start + 43.0, 40.0);
        let mut touch = |event| send(&mut state, Event::Touch(event), 0.0);
        touch(FingerPressed { id, position });
        touch(FingerPressed {
            id: other,
            position,
        });
        touch(FingerMoved {
            id: other,
            position: Point::ORIGIN,
        });
        touch(FingerLifted {
            id: other,
            position,
        });
        touch(FingerMoved {
            id,
            position: Point::new(start - 2.0, 40.0),
        });
        touch(if lost {
            FingerLost { id, position }
        } else {
            FingerLifted { id, position }
        });
        touch(FingerMoved {
            id,
            position: Point::ORIGIN,
        });
        assert_eq!(state.base_width(Feedback, width), start - 45.0);
    }
}
