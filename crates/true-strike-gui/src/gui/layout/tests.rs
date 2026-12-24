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
    let _dispatcher = state.dispatcher(|p| p == Channels);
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
}
