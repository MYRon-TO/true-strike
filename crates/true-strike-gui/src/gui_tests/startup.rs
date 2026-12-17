use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn delayed_fake_launcher() -> (
    Arc<dyn ApplicationLauncher>,
    Arc<AtomicUsize>,
    tokio::sync::oneshot::Receiver<()>,
    tokio::sync::oneshot::Sender<()>,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let launch_calls = Arc::clone(&calls);
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let entered_tx = Arc::new(Mutex::new(Some(entered_tx)));
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let release_rx = Arc::new(Mutex::new(Some(release_rx)));
    let launcher: Arc<dyn ApplicationLauncher> = Arc::new(move || {
        launch_calls.fetch_add(1, Ordering::SeqCst);
        entered_tx
            .lock()
            .expect("fake launcher mutex poisoned")
            .take()
            .expect("fake launcher called more than once")
            .send(())
            .expect("fake startup entry receiver dropped");
        let release_rx = release_rx
            .lock()
            .expect("fake launcher mutex poisoned")
            .take()
            .expect("fake launcher called more than once");
        async move {
            release_rx.await.expect("fake startup release dropped");
            crate::application::runtime::fake_application_port()
        }
    });
    (launcher, calls, entered_rx, release_tx)
}

async fn cleanup_started_shell(mut shell: Shell) {
    if let Some(runtime) = shell.started.take() {
        runtime._runtime.cleanup_for_test().await;
    }
}

#[tokio::test]
async fn injected_launcher_is_delayed_and_supplies_fake_application_port() {
    let (launcher, calls, entered, release) = delayed_fake_launcher();
    let mut shell = Shell::new(Arc::clone(&launcher));

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(update(&mut shell, Message::Start).units(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let startup = tokio::spawn(update::update_session::launch_application(launcher));
    entered.await.expect("fake startup did not begin");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!startup.is_finished());

    release.send(()).unwrap();
    let started = startup.await.unwrap();
    assert_eq!(update(&mut shell, Message::Started(started)).units(), 0);
    assert!(shell.started.is_some());
    assert!(
        shell
            .started
            .as_ref()
            .unwrap()
            .latest_frame
            .latest(&ChannelId::new("main").unwrap())
            .is_none()
    );

    cleanup_started_shell(shell).await;
}

#[tokio::test]
async fn close_during_injected_startup_attaches_shutdown_once_on_delivery() {
    let (launcher, calls, entered, release) = delayed_fake_launcher();
    let mut shell = Shell::new(Arc::clone(&launcher));
    let startup = tokio::spawn(update::update_session::launch_application(launcher));
    entered.await.expect("fake startup did not begin");

    assert_eq!(update(&mut shell, Message::WindowClose).units(), 0);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(!shell.shutdown_waiter_started);

    release.send(()).unwrap();
    let started = startup.await.unwrap();
    assert_eq!(update(&mut shell, Message::Started(started)).units(), 1);
    assert!(shell.shutdown_waiter_started);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    assert_eq!(update(&mut shell, Message::Exit).units(), 0);
    assert!(shell.shutdown_waiter_started);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);

    cleanup_started_shell(shell).await;
}
