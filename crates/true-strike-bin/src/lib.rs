//! Production composition root.

use std::sync::Arc;

#[cfg(test)]
pub(crate) use true_strike_application::app_controller;
pub(crate) use true_strike_application::domain;
pub(crate) use true_strike_application::{application, camera, config, frame_store, scheme};
pub(crate) use true_strike_inspection::{
    operators as builtin_operators, plan as inspection_plan, runtime as inspection_runtime,
};
pub(crate) mod shape {
    pub(crate) use true_strike_inspection::operators::shape_template_match::authoring_shape::{
        matching, preprocess, template,
    };
}

mod adapters;
mod bootstrap;
mod logging;

/// Starts the production process.
pub fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = config::AppConfig::fixed();
    config.validate()?;
    logging::init()?;
    bootstrap::run_gui(config)?;
    Ok(())
}

pub(crate) mod gui {
    use super::*;

    pub(crate) fn run(
        launcher: Arc<dyn application::runtime::ApplicationLauncher>,
    ) -> true_strike_gui::RunResult {
        true_strike_gui::run(launcher)
    }
}

/// Non-default bounded launcher used only by bin-owned GUI composition tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    use std::sync::Arc;

    use true_strike_application::camera::adapter::CameraDeviceFactory;
    use true_strike_application::camera::fake::{
        FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakeSourceImage,
    };
    use true_strike_gui::test_support::{CompositionFixture, ScenarioFuture, ScenarioLauncher};

    pub async fn start_application_with_camera_factory(
        camera_factory: Arc<dyn CameraDeviceFactory>,
    ) -> true_strike_application::application::runtime::ApplicationPort {
        crate::bootstrap::start_application_with_camera_factory(camera_factory).await
    }

    #[must_use]
    pub fn gui_scenario_launcher() -> ScenarioLauncher {
        Arc::new(|| -> ScenarioFuture {
            Box::pin(async {
                let barrier = FakeBarrier::new();
                let image = FakeSourceImage {
                    width: 1,
                    height: 1,
                    stride: 3,
                    format: true_strike_application::camera::fake::FakePixelFormat::Rgb8,
                    bytes: vec![1, 2, 3],
                };
                let (factory, _) = FakeCameraFactory::scripted(
                    [
                        FakeCaptureStep::Image(image),
                        FakeCaptureStep::Block(barrier.clone()),
                    ],
                    false,
                );
                let application =
                    crate::bootstrap::start_application_with_camera_factory(Arc::new(factory))
                        .await;
                CompositionFixture {
                    application,
                    camera_barrier: barrier,
                }
            })
        })
    }
}
