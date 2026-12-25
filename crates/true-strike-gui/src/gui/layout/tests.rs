use super::{Message::*, *};

#[test]
fn narrow_base_keeps_order_and_all_recovery_paths() {
    let mut state = State::default();
    assert_eq!(
        state.base_panels().collect::<Vec<_>>(),
        [Feedback, Observation, Stages]
    );
    for panel in [Decision, Channels] {
        state.update(state.dispatch(panel));
    }
    assert_eq!(state.base_panels().collect::<Vec<_>>(), ORDER);
    let width = 320.0;
    assert!(state.minimum() > width);
    for panel in ORDER {
        assert_eq!(state.base_width(panel, width), MIN);
    }
    state.update(Resize {
        left: Feedback,
        right: Observation,
        width,
        delta: 1.,
    });
    state.update(state.dispatch(Channels));
    assert_eq!(state.base_width(Observation, width), RAIL);
    assert_eq!(state.base_width(Channels, width), 0.0);
    assert_eq!(state.split_before(Stages), Some((Feedback, Stages)));
    state.update(state.dispatch(Observation));
    assert_eq!(state.visibility(Observation), Hidden);
    state.update(state.dispatch(Channels));
    state.update(state.dispatch(Observation));
    assert_eq!(state.base, [Expanded; 5]);
    let bar_height = |s: &State| s.dispatcher(|p| p == Channels).as_widget().size().height;
    assert_eq!(bar_height(&state), iced::Length::Fixed(40.0));
    assert_eq!(state.minimum(), 5.0 * MIN + 4.0 * 32.0);
}

#[test]
fn peek_preserves_geometry_and_maximize_is_reversible() {
    let mut state = State::default();
    let width = 1280.0;
    state.update(Resize {
        left: Feedback,
        right: Observation,
        width,
        delta: 40.0,
    });
    state.update(Collapse(Stages));
    let geometry = |s: &State| ORDER.map(|p| s.base_width(p, width));
    let original = geometry(&state);
    let peek = |p| Peek(p, iced::Point::new(20., 25.), iced::Size::new(width, 500.));
    state.update(peek(Stages));
    assert_eq!(state.peek.unwrap().0, Stages);
    assert_eq!(state.visibility(Stages), Collapsed);
    assert_eq!(geometry(&state), original);
    state.update(Dismiss);
    assert!(state.peek.is_none());
    state.update(Collapse(Observation));
    state.update(peek(Observation));
    assert!(state.peek.is_none());
    state.update(OpenBase(Observation));
    state.update(OpenBase(Channels));
    let saved = state.clone();
    for panel in [Observation, Channels, Feedback, Observation] {
        state.update(peek(Stages));
        state.update(Maximize(panel));
        assert!(state.peek.is_none());
        assert_eq!(state.maximized, Some(panel));
        state.update(Restore);
        assert_eq!(state, saved);
    }
    state.update(Close(Channels));
    assert_eq!(state.visibility(Channels), Hidden);
    assert_eq!(geometry(&state), original);
    #[cfg(debug_assertions)]
    {
        check_overlay_dispatch(iced::Length::Fixed(100.0), Some("base"));
        check_overlay_dispatch(iced::Fill, None);
    }
}

#[cfg(debug_assertions)]
#[test]
fn rail_delay_tracks_scrolled_cursor_and_cancels_on_exit_or_drag() {
    use iced::{
        Element, Event, Point, Rectangle, Size, Theme,
        advanced::{Layout, Shell, clipboard, layout::Limits, widget::Tree},
        mouse::{Button, Cursor, Event::*},
        time::{Duration, Instant},
        window::{Event::*, RedrawRequest},
    };
    let mut state = State::default();
    state.update(Collapse(Stages));
    let mut tree = Tree::empty();
    // Scrolled right by 400 px and offset below the warning and navigation bars.
    let viewport = Rectangle::new(Point::new(400., 104.), Size::new(240., 900.));
    let mut send = |state: &State, event, x: f32| {
        let mut view: Element<'_, Message, Theme, ()> = Element::new(hover::Watch::Rails(state));
        tree.diff(&view);
        let widget = view.as_widget_mut();
        let node = widget
            .layout(
                &mut tree,
                &(),
                &Limits::new(Size::ZERO, Size::new(state.minimum(), viewport.height)),
            )
            .move_to(Point::new(0., 104.));
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        widget.update(
            &mut tree,
            &event,
            Layout::new(&node),
            Cursor::Available(Point::new(x + 400., 305.)),
            &(),
            &mut clipboard::Null,
            &mut shell,
            &viewport,
        );
        assert!(!shell.is_event_captured());
        (shell.redraw_request(), messages)
    };
    let motion = |x| {
        Event::Mouse(CursorMoved {
            position: Point::new(x, 305.),
        })
    };
    let redraw = |now| Event::Window(RedrawRequested(now));
    let start = Instant::now();
    let RedrawRequest::At(due) = send(&state, motion(185.), 185.).0 else {
        panic!("missing hover deadline");
    };
    assert!(due >= start + Duration::from_millis(450));
    assert_eq!(send(&state, motion(230.), 230.).0, RedrawRequest::At(due));
    assert!(
        send(&state, redraw(due - Duration::from_millis(1)), 230.)
            .1
            .is_empty()
    );
    let (_, messages) = send(&state, redraw(due), 230.);
    assert!(
        matches!(messages.as_slice(), [Peek(Stages, p, size)] if *p == Point::new(230.,201.) && *size == viewport.size())
    );
    assert!(send(&state, redraw(due), 230.).1.is_empty());
    state.update(messages[0]);
    assert_eq!(send(&state, motion(185.), 185.).0, RedrawRequest::Wait);
    // Move directly onto the uncovered part of the same rail. Dismiss is still queued.
    state.update(Peek(Stages, Point::new(230., 230.), viewport.size()));
    let start = Instant::now();
    let RedrawRequest::At(next) = send(&state, motion(185.), 185.).0 else {
        panic!("missing deadline on popup exit");
    };
    state.update(Dismiss);
    assert!(next >= start + Duration::from_millis(450));
    assert!(
        matches!(send(&state, redraw(next), 185.).1.as_slice(), [Peek(Stages, p, _)] if *p == Point::new(185., 201.))
    );
    let late = redraw(due + Duration::from_secs(10));
    for event in [
        motion(160.),
        Event::Mouse(CursorLeft),
        Event::Window(Unfocused),
        Event::Window(Resized(viewport.size())),
        Event::Window(Rescaled(1.5)),
        Event::Mouse(ButtonPressed(Button::Left)),
    ] {
        assert!(matches!(
            send(&state, motion(185.), 185.).0,
            RedrawRequest::At(_)
        ));
        send(&state, event, 160.);
        assert!(send(&state, late.clone(), 185.).1.is_empty());
    }
    send(&state, motion(185.), 185.);
    assert!(send(&state, late.clone(), 185.).1.is_empty());
    send(&state, Event::Mouse(ButtonReleased(Button::Left)), 185.);
    send(&state, motion(185.), 185.);
    state.update(OpenBase(Decision));
    assert!(send(&state, late, 185.).1.is_empty());
}

#[cfg(debug_assertions)]
#[test]
fn peek_clamps_at_edges_and_watches_before_child_capture() {
    use iced::{
        Element, Event, Fill, Point, Rectangle, Size, Theme,
        advanced::{Layout, Shell, clipboard, layout::Limits, widget::Tree},
        mouse::{Button, Cursor, Event::*},
        widget::{Space, mouse_area, stack},
        window,
    };
    for size in [Size::new(160., 100.), Size::new(1100., 850.)] {
        for x in [0., size.width - 0.5] {
            for y in [0., size.height - 0.5] {
                let p = Point::new(x, y);
                let rect = hover::bounds(p, size);
                assert!(rect.contains(p));
                assert!(
                    rect.x >= 0.
                        && rect.y >= 0.
                        && rect.x + rect.width <= size.width
                        && rect.y + rect.height <= size.height
                );
            }
        }
    }
    let size = Size::new(1100., 850.);
    let p = Point::new(1080., 820.);
    let rect = hover::bounds(p, size);
    let area = |message| mouse_area(Space::new().width(Fill).height(Fill)).on_press(message);
    let popup = view::positioned(area(OpenBase(Stages)).into(), rect, |m| m);
    let mut view: Element<'_, Message, Theme, ()> = stack![area(Close(Feedback)), popup].into();
    let mut tree = Tree::new(&view);
    let widget = view.as_widget_mut();
    let node = widget.layout(&mut tree, &(), &Limits::new(Size::ZERO, size));
    let mut send = |event, position| {
        let mut messages = Vec::new();
        widget.update(
            &mut tree,
            &event,
            Layout::new(&node),
            Cursor::Available(position),
            &(),
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        messages
    };
    let motion = |position| Event::Mouse(CursorMoved { position });
    assert!(send(motion(p), p).is_empty());
    assert!(send(motion(rect.center()), rect.center()).is_empty());
    assert!(matches!(
        send(Event::Mouse(ButtonPressed(Button::Left)), p).as_slice(),
        [OpenBase(Stages)]
    ));
    for (event, position) in [
        (motion(Point::ORIGIN), Point::ORIGIN),
        (Event::Mouse(CursorLeft), p),
        (Event::Window(window::Event::Unfocused), p),
        (Event::Window(window::Event::Resized(size)), p),
        (Event::Window(window::Event::Rescaled(1.5)), p),
    ] {
        assert!(matches!(send(event, position).as_slice(), [Dismiss]));
    }
}

// iced's null renderer is available in debug builds. Exercise the same nested
// Stack as the operation layer, including its cursor levitation and capture.
#[cfg(debug_assertions)]
fn check_overlay_dispatch(width: iced::Length, right_edge: Option<&str>) {
    use iced::{
        Element, Event, Fill, Point, Rectangle, Size, Theme,
        advanced::{Layout, Shell, clipboard, layout::Limits, widget::Tree},
        mouse, touch,
        widget::{Space, container, mouse_area, stack},
    };
    let area = |name, width| {
        mouse_area(Space::new().width(width).height(Fill))
            .on_press(name)
            .on_scroll(move |_| name)
    };
    let front = container(area("child", 40.0)).width(width).height(Fill);
    let mut view: Element<'_, &str, Theme, ()> =
        stack![area("base", 200.0), shield(front, width)].into();
    let mut tree = Tree::new(&view);
    let size = Size::new(200.0, 80.0);
    let widget = view.as_widget_mut();
    let layout = widget.layout(&mut tree, &(), &Limits::new(Size::ZERO, size));
    for (x, expected) in [(20.0, Some("child")), (80.0, None), (160.0, right_edge)] {
        let position = Point::new(x, 40.0);
        for event in [
            Event::Touch(touch::Event::FingerPressed {
                id: touch::Finger(1),
                position,
            }),
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        ] {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            widget.update(
                &mut tree,
                &event,
                Layout::new(&layout),
                mouse::Cursor::Available(position),
                &(),
                &mut clipboard::Null,
                &mut shell,
                &Rectangle::with_size(size),
            );
            assert!(shell.is_event_captured(), "{x}: {event:?}");
            assert_eq!(messages, expected.as_slice(), "{x}: {event:?}");
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn resizing_across_minimum_preserves_panel_scroll_and_bounds_fill() {
    use iced::{
        Element, Fill, Rectangle, Size, Theme, Vector,
        advanced::{
            Layout,
            layout::Limits,
            widget::{Id, Operation, Tree, operation::Scrollable},
        },
        widget::{Space, scrollable, scrollable::AbsoluteOffset},
    };
    struct Probe(Option<(f32, Size)>);
    impl Operation for Probe {
        fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
            visit(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            assert!(content.width.is_finite());
            if id.is_some() {
                assert!(content.height > bounds.height);
                self.0 = Some((translation.y, bounds.size()));
                state.scroll_to(AbsoluteOffset {
                    x: None,
                    y: Some(90.),
                });
            }
        }
    }
    for show_warning in [true, false] {
        let mut tree = Tree::empty();
        for (width, expected) in [(400., 0.), (180., 90.), (400., 90.)] {
            let inner = scrollable(Space::new().width(Fill).height(800))
                .id("panel")
                .width(Fill)
                .height(Fill);
            let warning =
                (show_warning && width < MIN).then(|| Space::new().height(24).width(Fill).into());
            let mut view: Element<'_, (), Theme, ()> =
                view::viewport(inner.into(), f32::max(width, MIN), warning, None);
            tree.diff(&view);
            let size = Size::new(width, 250.);
            let widget = view.as_widget_mut();
            let node = widget.layout(&mut tree, &(), &Limits::new(Size::ZERO, size));
            assert_eq!(node.size(), size);
            let mut probe = Probe(None);
            widget.operate(&mut tree, Layout::new(&node), &(), &mut probe);
            let height = if show_warning && width < MIN {
                226.0
            } else {
                250.0
            };
            assert_eq!(probe.0, Some((expected, Size::new(width.max(MIN), height))));
        }
    }
}
