//! Interactive integration probe. All state and messages here are demonstration-only.

use iced::futures::SinkExt;
use iced::widget::{button, column, text};
use iced::{Element, Subscription, Task};
use std::time::Duration;
use true_strike_application::runtime::{BlockingTaskError, BlockingTaskReport, run_blocking};
use true_strike_tools as probe_runtime;

#[derive(Default)]
struct Probe {
    latest: u64,
    request_status: RequestStatus,
    blocking_status: BlockingStatus,
}

#[derive(Default)]
enum RequestStatus {
    #[default]
    NotRequested,
    Waiting,
    Received(u64),
    Failed,
}

#[derive(Default)]
enum BlockingStatus {
    #[default]
    NotStarted,
    Running,
    Finished(String),
    Failed,
}

#[derive(Clone, Debug)]
enum Message {
    Latest(u64),
    Request,
    RequestFinished(Result<u64, probe_runtime::ReliableRequestError>),
    StartBlocking,
    BlockingFinished(Result<BlockingTaskReport<u64>, BlockingTaskError>),
}

fn latest_samples() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(1, async |mut output| {
        let (sender, mut receiver) = probe_runtime::latest_value_channel(0);
        tokio::spawn(probe_runtime::produce_samples(
            sender,
            Duration::from_millis(50),
        ));
        while receiver.changed().await.is_ok() {
            let value = *receiver.borrow_and_update();
            if output.send(Message::Latest(value)).await.is_err() {
                break;
            }
        }
    })
}

fn update(probe: &mut Probe, message: Message) -> Task<Message> {
    match message {
        Message::Latest(value) => probe.latest = value,
        Message::Request => {
            probe.request_status = RequestStatus::Waiting;
            return Task::perform(
                probe_runtime::reliable_request(73),
                Message::RequestFinished,
            );
        }
        Message::RequestFinished(Ok(value)) => {
            probe.request_status = RequestStatus::Received(value);
        }
        Message::RequestFinished(Err(_)) => probe.request_status = RequestStatus::Failed,
        Message::StartBlocking => {
            probe.blocking_status = BlockingStatus::Running;
            return Task::perform(
                run_blocking(|| {
                    std::thread::sleep(Duration::from_secs(3));
                    99
                }),
                Message::BlockingFinished,
            );
        }
        Message::BlockingFinished(Ok(report)) => {
            probe.blocking_status = BlockingStatus::Finished(format!(
                "value {}, dedicated thread {:?}",
                report.value, report.thread_id
            ));
        }
        Message::BlockingFinished(Err(_)) => probe.blocking_status = BlockingStatus::Failed,
    }
    Task::none()
}

fn request_text(status: &RequestStatus) -> String {
    match status {
        RequestStatus::NotRequested => "not requested".into(),
        RequestStatus::Waiting => "waiting (local result has not changed)".into(),
        RequestStatus::Received(value) => format!("reliable response received: {value}"),
        RequestStatus::Failed => "response channel failed".into(),
    }
}

fn blocking_text(status: &BlockingStatus) -> &str {
    match status {
        BlockingStatus::NotStarted => "not started",
        BlockingStatus::Running => "running for 3 seconds; latest value must keep refreshing",
        BlockingStatus::Finished(value) => value,
        BlockingStatus::Failed => "blocking worker failed",
    }
}

fn view(probe: &Probe) -> Element<'_, Message> {
    column![
        text("iced / Tokio / blocking integration probe"),
        text(format!("replacement-style latest value: {}", probe.latest)),
        button("send reliable one-shot request").on_press(Message::Request),
        text(request_text(&probe.request_status)),
        button("start dedicated blocking work").on_press(Message::StartBlocking),
        text(blocking_text(&probe.blocking_status)),
        text("The window should remain responsive and closable while work runs."),
    ]
    .padding(20)
    .spacing(12)
    .into()
}

fn subscription(_probe: &Probe) -> Subscription<Message> {
    Subscription::run(latest_samples)
}

fn main() -> iced::Result {
    iced::application(Probe::default, update, view)
        .title("True Strike iced/Tokio probe")
        .subscription(subscription)
        .run()
}
