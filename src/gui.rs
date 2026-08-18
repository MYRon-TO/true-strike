//! Minimal iced integration boundary; no business state or protocol lives here.

use iced::widget::{column, text};
use iced::{Element, Subscription, Task};
use std::time::Duration;

#[derive(Default)]
struct Shell {
    refreshes: u64,
}

#[derive(Clone, Debug)]
enum Message {
    Refresh,
}

fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::Refresh => shell.refreshes = shell.refreshes.saturating_add(1),
    }
    Task::none()
}

fn view(shell: &Shell) -> Element<'_, Message> {
    column![
        text("True Strike — foundation GUI probe"),
        text(format!("GUI refreshes: {}", shell.refreshes)),
    ]
    .padding(20)
    .spacing(10)
    .into()
}

fn subscription(_shell: &Shell) -> Subscription<Message> {
    iced::time::every(Duration::from_millis(100)).map(|_| Message::Refresh)
}

/// Starts the minimal application shell after startup validation.
pub fn run() -> iced::Result {
    iced::application(Shell::default, update, view)
        .title("True Strike")
        .subscription(subscription)
        .run()
}
