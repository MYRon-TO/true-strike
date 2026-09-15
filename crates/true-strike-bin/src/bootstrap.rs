//! Production application component composition.

use std::sync::Arc;

use crate::inspection_plan::InspectionPlanBuilder;
use crate::{
    application::runtime::{ApplicationLauncher, ApplicationPort, ApplicationRuntime},
    camera::adapter::CameraDeviceFactory,
    config::AppConfig,
    domain::{
        id::FrameIdGenerator,
        time::{SystemTimeDriver, SystemUtcClock},
    },
    frame_store::latest_frame_store_with_shutdown,
    inspection_runtime::actor::spawn as spawn_inspection,
    scheme::{OperatorEditorCatalog, OperatorRegistry, SchemeManager},
};
use true_strike_adapters::V4lCameraFactory;
use true_strike_application::composition::{
    AppControllerShutdownDependencies, CameraSessionDependencies, spawn_app_controller,
};
#[cfg(test)]
use true_strike_application::test_support::ShutdownStage;

struct ProductionApplicationLauncher {
    config: AppConfig,
}

impl ApplicationLauncher for ProductionApplicationLauncher {
    fn launch(&self) -> crate::application::runtime::ApplicationLaunchFuture {
        let config = self.config;
        Box::pin(async move {
            validate_before_resource_creation(config, || ());
            let camera_factory = Arc::new(V4lCameraFactory::new());
            start_application_with_config(config, camera_factory, None).await
        })
    }
}

/// Starts iced with the validated fixed production component graph injected as a launcher.
pub fn run_gui(config: AppConfig) -> true_strike_gui::RunResult {
    validate_before_resource_creation(config, || ());
    let launcher: Arc<dyn ApplicationLauncher> = Arc::new(ProductionApplicationLauncher { config });
    crate::gui::run(launcher)
}

/// Starts the production graph with an injected camera adapter for automated verification.
///
/// The factory is consumed by the Camera Actor and is never exposed through the application port.
pub async fn start_application_with_camera_factory(
    camera_factory: Arc<dyn CameraDeviceFactory>,
) -> ApplicationPort {
    start_application_with_config(AppConfig::fixed(), camera_factory, None).await
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) async fn start_application_with_camera_factory_and_shutdown_receipts(
    camera_factory: Arc<dyn CameraDeviceFactory>,
    stage_receipts: tokio::sync::mpsc::UnboundedSender<ShutdownStage>,
) -> ApplicationPort {
    start_application_with_config(AppConfig::fixed(), camera_factory, Some(stage_receipts)).await
}

async fn start_application_with_config(
    config: AppConfig,
    camera_factory: Arc<dyn CameraDeviceFactory>,
    #[cfg(test)] stage_receipts: Option<tokio::sync::mpsc::UnboundedSender<ShutdownStage>>,
    #[cfg(not(test))] _stage_receipts: Option<()>,
) -> ApplicationPort {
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

    ApplicationPort {
        client: controller.client,
        snapshots: controller.snapshots,
        latest_frame,
        editor_catalog,
        runtime: ApplicationRuntime::new(controller.completion),
    }
}

fn validate_before_resource_creation<T>(config: AppConfig, create: impl FnOnce() -> T) -> T {
    config
        .validate()
        .expect("fixed application configuration must be valid before startup");
    create()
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
        let runtime = ApplicationRuntime::new(app_controller);

        runtime.cleanup_for_test().await;
    }

    #[tokio::test]
    async fn startup_exposes_formal_editor_catalog_without_accessing_camera_factory() {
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
            "startup must neither enumerate nor open a camera session"
        );

        started.runtime.cleanup_for_test().await;
    }
}

#[cfg(test)]
#[path = "bootstrap_actor_recovery_tests.rs"]
mod actor_recovery_tests;
