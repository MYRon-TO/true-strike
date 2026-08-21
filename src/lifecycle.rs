//! Production application component composition.

use std::sync::Arc;

use tokio::{sync::watch, task::JoinHandle};

use crate::{
    app_controller::{
        actor::{AppControllerClient, spawn_app_controller},
        snapshot::AppViewSnapshot,
    },
    camera::{
        NokhwaCameraFactory,
        actor::{CameraActorClient, spawn_camera_actor},
        adapter::CameraDeviceFactory,
    },
    config::AppConfig,
    domain::{
        id::FrameIdGenerator,
        time::{SystemTimeDriver, SystemUtcClock},
    },
    frame_store::{LatestFrameReader, latest_frame_store},
    inspection::{
        actor::{InspectionActorClient, spawn as spawn_inspection},
        worker::InspectionWorker,
    },
    scheme::{OperatorRegistry, SchemeManager},
};

/// The only application capabilities made available to the GUI.
pub struct StartedApplication {
    pub client: AppControllerClient,
    pub snapshots: watch::Receiver<AppViewSnapshot>,
    pub latest_frame: LatestFrameReader,
    /// Opaque ownership of every supervised background component.
    pub runtime: ApplicationRuntime,
}

/// Opaque owner of all stage-6 background drivers and shutdown capabilities.
pub struct ApplicationRuntime {
    app_controller: JoinHandle<()>,
    camera_client: CameraActorClient,
    camera_driver: JoinHandle<()>,
    inspection_client: InspectionActorClient,
    inspection_driver: JoinHandle<()>,
    inspection_worker: InspectionWorker,
}

impl ApplicationRuntime {
    /// Explicit test cleanup; this is not the stage-8 application shutdown state machine.
    #[doc(hidden)]
    pub async fn cleanup_for_test(self) {
        self.app_controller.abort();
        let _ = self.app_controller.await;
        self.camera_client.stop().await;
        self.camera_driver.abort();
        let _ = self.camera_driver.await;
        self.inspection_client.close().await;
        self.inspection_driver
            .await
            .expect("inspection actor failed during test cleanup");
        self.inspection_worker
            .close()
            .await
            .expect("inspection worker failed during test cleanup");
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
    validate_before_resource_creation(AppConfig::fixed(), || ());

    let registry = Arc::new(OperatorRegistry::formal());
    let scheme_manager = SchemeManager::new(registry);
    let (writer, latest_frame) = latest_frame_store();

    let time = Arc::new(SystemTimeDriver::new());
    let inspection = spawn_inspection(Arc::new(SystemUtcClock), time.clone(), time);
    let (inspection_handle, inspection_worker) = inspection;
    let inspection_projection = inspection_handle.client.projection();
    let inspection_client = inspection_handle.client.clone();

    let camera = spawn_camera_actor(
        writer,
        camera_factory,
        Arc::new(SystemUtcClock),
        FrameIdGenerator::new(),
    );
    let camera_client = camera.client.clone();

    let mut controller = spawn_app_controller(
        camera.client,
        scheme_manager,
        latest_frame.clone(),
        inspection_handle.client,
        inspection_projection,
        inspection_handle.events,
    );
    controller.wait_until_running().await;

    StartedApplication {
        client: controller.client,
        snapshots: controller.snapshots,
        latest_frame,
        runtime: ApplicationRuntime {
            app_controller: controller.completion,
            camera_client,
            camera_driver: camera.completion,
            inspection_client,
            inspection_driver: inspection_handle.driver,
            inspection_worker,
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
}
