//! Production application component composition.

use std::sync::Arc;

use tokio::{sync::watch, task::JoinHandle};

use crate::{
    app_controller::{
        actor::{AppControllerClient, AppControllerShutdownDependencies, spawn_app_controller},
        snapshot::AppViewSnapshot,
    },
    camera::{NokhwaCameraFactory, actor::spawn_camera_actor, adapter::CameraDeviceFactory},
    config::AppConfig,
    domain::{
        id::FrameIdGenerator,
        time::{SystemTimeDriver, SystemUtcClock},
    },
    frame_store::{LatestFrameReader, latest_frame_store_with_shutdown},
    inspection::actor::spawn as spawn_inspection,
    scheme::{OperatorEditorCatalog, OperatorRegistry, SchemeManager},
};

/// The only application capabilities made available to the GUI.
pub struct StartedApplication {
    pub client: AppControllerClient,
    pub snapshots: watch::Receiver<AppViewSnapshot>,
    pub latest_frame: LatestFrameReader,
    pub editor_catalog: Arc<OperatorEditorCatalog>,
    /// Opaque ownership of every supervised background component.
    pub runtime: ApplicationRuntime,
}

/// Opaque supervisor for the application controller's normal termination.
pub struct ApplicationRuntime {
    app_controller: JoinHandle<()>,
}

impl ApplicationRuntime {
    /// Explicit test cleanup; this is not the stage-8 application shutdown state machine.
    #[doc(hidden)]
    pub async fn cleanup_for_test(self) {
        self.app_controller.abort();
        let _ = self.app_controller.await;
    }
}

/// Starts the fixed production component graph using the `/dev/video0` adapter.
pub async fn start_application() -> StartedApplication {
    start_application_with_camera_factory(Arc::new(NokhwaCameraFactory::new())).await
}

/// Starts the production graph with an injected camera adapter for automated verification.
///
/// The returned capabilities are identical to [`start_application`]; the factory is consumed by
/// the Camera Actor and never exposed to the GUI.
pub async fn start_application_with_camera_factory(
    camera_factory: Arc<dyn CameraDeviceFactory>,
) -> StartedApplication {
    let config = AppConfig::fixed();
    validate_before_resource_creation(config, || ());

    let registry = Arc::new(OperatorRegistry::formal());
    let editor_catalog = Arc::new(OperatorEditorCatalog::from_registry(&registry));
    let scheme_manager = SchemeManager::new(Arc::clone(&registry));
    let (writer, latest_frame, store_shutdown) = latest_frame_store_with_shutdown();

    let time = Arc::new(SystemTimeDriver::new());
    let inspection = spawn_inspection(Arc::new(SystemUtcClock), time.clone(), time);
    let (inspection_handle, inspection_worker) = inspection;
    let inspection_projection = inspection_handle.client.projection();

    let camera = spawn_camera_actor(
        writer,
        camera_factory,
        Arc::new(SystemUtcClock),
        FrameIdGenerator::new(),
    );

    let inspection_client = inspection_handle.client.clone();
    let mut controller = spawn_app_controller(
        camera.client,
        scheme_manager,
        latest_frame.clone(),
        inspection_handle.client,
        inspection_projection,
        inspection_handle.events,
        AppControllerShutdownDependencies::new(
            camera.shutdown,
            camera.completion,
            inspection_client,
            inspection_handle.driver,
            inspection_worker,
            store_shutdown,
            config,
        ),
    );
    controller.wait_until_running().await;

    StartedApplication {
        client: controller.client,
        snapshots: controller.snapshots,
        latest_frame,
        editor_catalog,
        runtime: ApplicationRuntime {
            app_controller: controller.completion,
        },
    }
}

fn validate_before_resource_creation<T>(config: AppConfig, create: impl FnOnce() -> T) -> T {
    config
        .validate()
        .expect("fixed application configuration must be valid before startup");
    create()
}

/// Starts the validated minimal GUI composition.
pub fn run_gui() -> iced::Result {
    crate::gui::run()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[test]
    fn invalid_configuration_panics_before_resource_creation() {
        let created = AtomicBool::new(false);
        let mut config = AppConfig::fixed();
        config.camera_stop_deadline = std::time::Duration::ZERO;

        let result = std::panic::catch_unwind(|| {
            validate_before_resource_creation(config, || created.store(true, Ordering::SeqCst));
        });

        assert!(result.is_err());
        assert!(!created.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn runtime_contains_only_the_app_controller_supervisor() {
        let app_controller = tokio::spawn(std::future::pending());
        let runtime = ApplicationRuntime { app_controller };

        // Destructuring is intentionally exhaustive: adding a component shutdown capability here
        // would make this ownership test fail to compile until explicitly reviewed.
        let ApplicationRuntime { app_controller } = runtime;
        app_controller.abort();
        let _ = app_controller.await;
    }

    #[tokio::test]
    async fn startup_exposes_formal_editor_catalog() {
        let (factory, receipts) = crate::camera::fake::FakeCameraFactory::scripted([], false);
        let started = start_application_with_camera_factory(Arc::new(factory)).await;

        let entries: Vec<_> = started.editor_catalog.entries().collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].operator_id,
            crate::scheme::OperatorRegistry::formal()
                .descriptors()
                .next()
                .unwrap()
                .config
                .operator_id
        );
        assert_eq!(entries[0].display_name, "ROI 颜色均值匹配");
        assert!(receipts.try_recv().is_ok());

        started.runtime.cleanup_for_test().await;
    }
}
