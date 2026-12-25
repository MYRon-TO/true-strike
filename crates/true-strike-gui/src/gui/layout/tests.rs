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
    state.update(state.dispatch(Observation));
    state.update(Close(Channels));
    assert_eq!(state.base_width(Observation, width), RAIL);
    assert_eq!(state.base_width(Channels, width), 0.0);
    assert_eq!(state.split_before(Stages), Some((Feedback, Stages)));
    state.update(state.dispatch(Channels));
    state.update(state.dispatch(Observation));
    assert_eq!(state.base, [Expanded; 5]);
    let bar_height = |s: &State| s.dispatcher(|p| p == Channels).as_widget().size().height;
    assert_eq!(bar_height(&state), iced::Length::Fixed(40.0));
    assert_eq!(state.target(), 32.0);
    state.set_touch_mode(true);
    assert_eq!(state.target(), 44.0);
    assert_eq!(state.minimum(), 5.0 * state.panel_min() + 4.0 * 44.0);
    assert_eq!(state.base, [Expanded; 5]);
    assert_eq!(bar_height(&state), iced::Length::Fixed(52.0));
}

#[test]
fn overlay_preserves_geometry_and_maximize_is_reversible() {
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
    for panel in ORDER {
        state.update(OpenOverlay(panel));
        assert_eq!(state.overlay(panel).is_some(), panel != Observation);
        assert_eq!(geometry(&state), original);
    }
    state.update(Collapse(Decision));
    let saved = state.clone();
    for panel in [Observation, Channels, Feedback, Observation] {
        state.update(Maximize(panel));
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
                view::viewport(inner.into(), f32::max(width, MIN), warning);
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
