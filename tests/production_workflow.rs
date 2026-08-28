#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike::{
    app_controller::{
        message::{
            EnterProductionModeResponse, ReturnHomeResponse, StartProductionInspectionResponse,
        },
        snapshot::{InspectionStatus, Screen},
    },
    camera::adapter::{CameraAdapterError, CameraDevice, CameraDeviceFactory, CapturedImage},
    domain::time::UtcClock,
    inspection::presentation::InspectionPresentationOutcome,
    lifecycle::start_application_with_camera_factory,
};

#[derive(Clone, Default)]
struct FrameGate(Arc<(Mutex<bool>, Condvar)>);

impl FrameGate {
    fn publish(&self) {
        let (ready, changed) = &*self.0;
        *ready.lock().unwrap() = true;
        changed.notify_all();
    }
}

struct FakeFactory(FrameGate);

impl CameraDeviceFactory for FakeFactory {
    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        Ok(Box::new(FakeCamera(self.0.clone())))
    }
}

struct FakeCamera(FrameGate);

impl CameraDevice for FakeCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (ready, changed) = &*self.0.0;
        let mut ready = ready.lock().unwrap();
        while !*ready {
            ready = changed.wait(ready).unwrap();
        }
        drop(ready);
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 2,
            height: 2,
            pixels: vec![0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0],
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

async fn wait_for_snapshot(
    snapshots: &mut tokio::sync::watch::Receiver<
        true_strike::app_controller::snapshot::AppViewSnapshot,
    >,
    predicate: impl Fn(&true_strike::app_controller::snapshot::AppViewSnapshot) -> bool,
) {
    loop {
        if predicate(&snapshots.borrow()) {
            return;
        }
        snapshots.changed().await.unwrap();
    }
}

#[tokio::test]
async fn production_graph_completes_the_no_gui_workflow() {
    let gate = FrameGate::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;

    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));
    assert_eq!(
        application.client.start_production_inspection().await,
        StartProductionInspectionResponse::InvalidMode(
            true_strike::app_controller::message::InvalidMode {
                command:
                    true_strike::app_controller::message::AppCommandKind::StartProductionInspection,
                actual: true_strike::app_controller::state::AppMode::Home,
                expected: true_strike::app_controller::state::AppMode::ProductionMode,
            }
        )
    );

    let directory = support::temp_directory();
    let config_path = directory.path().join("production.json");
    support::write_utf8(
        &config_path,
        include_str!("fixtures/config/core_documented_v2.json"),
    )
    .unwrap();
    assert!(matches!(
        application
            .client
            .enter_production_mode(config_path.clone())
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    assert_eq!(
        application.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame
    );

    gate.publish();
    while application.latest_frame.latest().is_none() {
        tokio::task::yield_now().await;
    }
    let accepted = application.client.start_production_inspection().await;
    assert!(matches!(
        accepted,
        StartProductionInspectionResponse::InspectionAccepted(_)
    ));
    wait_for_snapshot(&mut application.snapshots, |snapshot| {
        matches!(
            &snapshot.screen,
            Screen::Production(production)
                if production.presentation.as_ref().is_some_and(|presentation| matches!(
                    presentation.outcome(),
                    InspectionPresentationOutcome::Completed(_)
                ))
        )
    })
    .await;
    assert!(matches!(
        application.snapshots.borrow().inspection_status,
        InspectionStatus::Idle
    ));
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Production(production) = &snapshot.screen else {
            panic!("Production expected");
        };
        let presentation = production
            .presentation
            .as_ref()
            .expect("completed presentation");
        assert_eq!(
            presentation.frame().frame_id(),
            presentation.metadata().frame_id()
        );
        assert_eq!(presentation.metadata().scheme_id().as_str(), "scheme_a");
        assert_eq!(presentation.metadata().scheme_revision(), 1);
        assert_eq!(presentation.stage_identities().len(), 1);
        assert_eq!(
            presentation.stage_identities()[0].stage_id().as_str(),
            "color_check"
        );
        assert_eq!(
            presentation.stage_identities()[0].display_name(),
            "颜色检查阶段"
        );
        let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
            panic!("completed output expected");
        };
        assert_eq!(output.stage_outputs.len(), 1);
        assert_eq!(output.stage_outputs[0].stage_id.as_str(), "color_check");
        assert_eq!(output.stage_outputs[0].output.fields.len(), 11);
        assert_eq!(output.measurements.len(), 10);
        assert!(
            output
                .measurements
                .iter()
                .all(|measurement| measurement.stage_id.as_str() == "color_check")
        );
        assert!(matches!(
            output.visualization,
            true_strike::inspection::result::Visualization::None
        ));
    }

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));
    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
