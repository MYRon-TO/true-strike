//! Stable application startup and runtime boundary.

use std::{future::Future, pin::Pin, sync::Arc};

use tokio::{
    sync::watch,
    task::{JoinError, JoinHandle},
};

use crate::{
    app_controller::{actor::AppControllerClient, snapshot::AppViewSnapshot},
    frame_store::LatestFrameReader,
};

use super::editing::OperatorEditorCatalog;

/// The command and read-only capabilities exposed by a running application.
pub struct ApplicationPort {
    pub client: AppControllerClient,
    pub snapshots: watch::Receiver<AppViewSnapshot>,
    pub latest_frame: LatestFrameReader,
    pub editor_catalog: Arc<OperatorEditorCatalog>,
    /// Opaque ownership of the application controller's completion.
    pub runtime: ApplicationRuntime,
}

/// Opaque completion guard for the application controller.
///
/// Dropping this guard detaches the controller task. It does not abort the task or initiate
/// application shutdown.
pub struct ApplicationRuntime {
    app_controller: JoinHandle<()>,
}

impl ApplicationRuntime {
    pub(crate) fn new(app_controller: JoinHandle<()>) -> Self {
        Self { app_controller }
    }

    /// Consumes the guard and waits for normal controller termination.
    pub async fn join(self) -> Result<(), JoinError> {
        self.app_controller.await
    }

    /// Explicit test cleanup; this is not the application shutdown state machine.
    #[cfg(test)]
    pub async fn cleanup_for_test(self) {
        self.app_controller.abort();
        let _ = self.app_controller.await;
    }
}

/// Boxed asynchronous application launch operation.
pub type ApplicationLaunchFuture = Pin<Box<dyn Future<Output = ApplicationPort> + Send + 'static>>;

/// Injectable, object-safe application startup boundary.
pub trait ApplicationLauncher: Send + Sync {
    fn launch(&self) -> ApplicationLaunchFuture;
}

impl<F, Fut> ApplicationLauncher for F
where
    F: Fn() -> Fut + Send + Sync,
    Fut: Future<Output = ApplicationPort> + Send + 'static,
{
    fn launch(&self) -> ApplicationLaunchFuture {
        Box::pin((self)())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app_controller::{
            snapshot::{AppViewSnapshot, CameraStatus, CommandStatus, InspectionStatus, Screen},
            state::ApplicationLifecycle,
        },
        frame_store::latest_frame_store,
        scheme::{OperatorEditorCatalog, OperatorRegistry},
    };

    fn fake_port() -> ApplicationPort {
        let (_snapshots_tx, snapshots) = watch::channel(AppViewSnapshot {
            lifecycle: ApplicationLifecycle::Starting,
            screen: Screen::Unavailable,
            camera_status: CameraStatus::Starting,
            inspection_status: InspectionStatus::Unavailable,
            command_status: CommandStatus::Idle,
        });
        let (_latest_frame_writer, latest_frame) = latest_frame_store();
        let editor_catalog = Arc::new(OperatorEditorCatalog::from_registry(
            &OperatorRegistry::new(vec![], std::time::Duration::from_secs(1)),
        ));

        ApplicationPort {
            client: AppControllerClient::disconnected_for_test(),
            snapshots,
            latest_frame,
            editor_catalog,
            runtime: ApplicationRuntime::new(tokio::spawn(std::future::pending())),
        }
    }

    #[tokio::test]
    async fn fake_launcher_returns_complete_port_without_production_factory() {
        let launcher: Arc<dyn ApplicationLauncher> = Arc::new(|| async { fake_port() });

        let port = launcher.launch().await;

        assert!(port.latest_frame.latest().is_none());
        assert!(port.editor_catalog.entries().next().is_none());
        port.runtime.cleanup_for_test().await;
    }

    #[tokio::test]
    async fn completion_join_waits_for_controller_task() {
        let runtime = ApplicationRuntime::new(tokio::spawn(async {}));

        assert!(runtime.join().await.is_ok());
    }

    #[tokio::test]
    async fn dropping_completion_guard_detaches_without_aborting() {
        let (completed_tx, completed_rx) = tokio::sync::oneshot::channel();
        let runtime = ApplicationRuntime::new(tokio::spawn(async move {
            tokio::task::yield_now().await;
            let _ = completed_tx.send(());
        }));

        drop(runtime);

        assert_eq!(completed_rx.await, Ok(()));
    }
}
