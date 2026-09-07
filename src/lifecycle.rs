//! Production application component composition.

use std::sync::Arc;

use tokio::{sync::watch, task::JoinHandle};

use crate::inspection_plan::InspectionPlanBuilder;
use crate::{
    app_controller::{
        actor::{
            AppControllerClient, AppControllerShutdownDependencies, CameraSessionDependencies,
            spawn_app_controller,
        },
        snapshot::AppViewSnapshot,
    },
    camera::{NokhwaCameraFactory, adapter::CameraDeviceFactory},
    config::AppConfig,
    domain::{
        id::FrameIdGenerator,
        time::{SystemTimeDriver, SystemUtcClock},
    },
    frame_store::{LatestFrameReader, latest_frame_store_with_shutdown},
    inspection_runtime::actor::spawn as spawn_inspection,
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

/// Starts the fixed production component graph with the production camera adapter.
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
    start_application_with_camera_factory_inner(camera_factory, None).await
}

#[cfg(test)]
pub(crate) async fn start_application_with_camera_factory_and_shutdown_receipts(
    camera_factory: Arc<dyn CameraDeviceFactory>,
    stage_receipts: tokio::sync::mpsc::UnboundedSender<crate::app_controller::actor::ShutdownStage>,
) -> StartedApplication {
    start_application_with_camera_factory_inner(camera_factory, Some(stage_receipts)).await
}

async fn start_application_with_camera_factory_inner(
    camera_factory: Arc<dyn CameraDeviceFactory>,
    #[cfg(test)] stage_receipts: Option<
        tokio::sync::mpsc::UnboundedSender<crate::app_controller::actor::ShutdownStage>,
    >,
    #[cfg(not(test))] _stage_receipts: Option<()>,
) -> StartedApplication {
    let config = AppConfig::fixed();
    validate_before_resource_creation(config, || ());

    let registry = Arc::new(OperatorRegistry::formal(
        config.inspection_cancellation_grace_period,
    ));
    let editor_catalog = Arc::new(OperatorEditorCatalog::from_registry(&registry));
    let presentation_registry = Arc::new(crate::adapters::presentation::builtin_registry());
    let plan_builder = Arc::new(InspectionPlanBuilder::new(Arc::clone(&registry)));
    let scheme_manager = SchemeManager::new(plan_builder);
    let (writer, latest_frame, store_shutdown) = latest_frame_store_with_shutdown();

    let time = Arc::new(SystemTimeDriver::new());
    let inspection = spawn_inspection(
        Arc::new(SystemUtcClock),
        time.clone(),
        time,
        config.inspection_execution_timeout,
        config.inspection_cancellation_grace_period,
    );
    let (inspection_handle, inspection_worker) = inspection;
    let inspection_projection = inspection_handle.client.projection();

    let camera = CameraSessionDependencies::new(
        camera_factory,
        writer,
        store_shutdown.clone(),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );

    let inspection_client = inspection_handle.client.clone();
    let mut controller = spawn_app_controller(
        camera,
        scheme_manager,
        latest_frame.clone(),
        inspection_handle.client,
        Arc::new(crate::adapters::authoring::BuiltinAuthoringAdapter),
        presentation_registry,
        inspection_projection,
        inspection_handle.events,
        {
            let dependencies = AppControllerShutdownDependencies::new(
                inspection_client,
                inspection_handle.driver,
                inspection_worker,
                store_shutdown,
                config,
            );
            #[cfg(test)]
            let dependencies = if let Some(receipts) = stage_receipts {
                dependencies.with_stage_receipts(receipts)
            } else {
                dependencies
            };
            dependencies
        },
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
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.operator_id.as_str(), entry.display_name.as_str()))
                .collect::<Vec<_>>(),
            [
                ("color_mean_match", "ROI 颜色均值匹配"),
                ("shape_template_match", "轮廓模板匹配"),
            ]
        );
        assert!(
            receipts.try_recv().is_err(),
            "startup must not create or open a camera session"
        );

        started.runtime.cleanup_for_test().await;
    }
}
