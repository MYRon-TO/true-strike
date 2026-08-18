//! Application startup coordination boundary.

/// Starts the validated minimal GUI composition.
pub fn run_gui() -> iced::Result {
    crate::gui::run()
}
