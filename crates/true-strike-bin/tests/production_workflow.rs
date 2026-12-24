#[path = "support/marked.rs"]
mod marked;
#[path = "production_workflow/multi_camera.rs"]
mod multi_camera;
#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{
            BeginPairingResponse, EnterProductionModeResponse, PairingId, PairingSource,
            ReturnHomeResponse, StartProductionInspectionResponse,
        },
        snapshot::{InspectionStatus, Screen},
    },
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraOpenError, CapturedImage,
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, OperatorId, StageId},
        time::{UtcClock, UtcTimestamp},
    },
    inspection::{
        presentation::InspectionPresentationOutcome,
        result::{Visualization, VisualizationGeometry, VisualizationSemantic},
    },
    scheme::{
        DecisionRule, InspectionSchemeConfig, OperatorRegistry, StageConfig, decode, encode,
        operators::{
            color_mean_match::NormalizedRoi,
            shape_template_match::authoring::{AuthoringValues, build_new_parameters},
        },
    },
    shape::{
        matching::MatchParameters,
        preprocess::{EdgeThresholds, ExtractionOutcome, extract_shape_template},
    },
};
use true_strike_bin::test_support::start_application_with_camera_factory;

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
async fn pairing(
    application: &true_strike::application::runtime::ApplicationPort,
    path: &std::path::Path,
) -> PairingId {
    let BeginPairingResponse::PairingStarted { pairing_id, .. } = application
        .client
        .begin_pairing(PairingSource::Production(path.into()))
        .await
    else {
        panic!()
    };
    pairing_id
}

impl CameraDeviceFactory for FakeFactory {
    fn enumerate(&self) -> support::Enumeration {
        support::cameras()
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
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

struct MixedFactory(FrameGate);

impl CameraDeviceFactory for MixedFactory {
    fn enumerate(&self) -> support::Enumeration {
        support::cameras()
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        Ok(Box::new(MixedCamera(self.0.clone())))
    }
}

struct MixedCamera(FrameGate);

fn mixed_pixels() -> Vec<u8> {
    support::rgb_by_coordinate(1280, 720, |x, y| {
        if (400..800).contains(&x) && (200..500).contains(&y) {
            [255, 255, 255]
        } else {
            [0, 0, 0]
        }
    })
    .pixels
}

impl CameraDevice for MixedCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (ready, changed) = &*self.0.0;
        let mut ready = ready.lock().unwrap();
        while !*ready {
            ready = changed.wait(ready).unwrap();
        }
        drop(ready);
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 1280,
            height: 720,
            pixels: mixed_pixels(),
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

fn mixed_config() -> InspectionSchemeConfig {
    let template_frame = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1280, 720, mixed_pixels()).unwrap(),
    );
    let roi = NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let thresholds = EdgeThresholds::default();
    let ExtractionOutcome::Completed(extracted) =
        extract_shape_template(&template_frame, roi, thresholds, None)
    else {
        panic!("deterministic shape template must extract");
    };
    let mut config: InspectionSchemeConfig = decode(include_bytes!(
        "../../../tests/fixtures/config/core_documented_v3.json"
    ))
    .unwrap();
    config.scheme_id = true_strike::domain::id::SchemeId::new("mixed_plan").unwrap();
    config.name = "Mixed accepted plan".into();
    config.channels[0].stages[0].display_name = "Accepted color".into();
    config.channels[0].stages.push(StageConfig {
        stage_id: StageId::new("shape_check").unwrap(),
        display_name: "Accepted shape".into(),
        operator_id: OperatorId::new("shape_template_match").unwrap(),
        enabled: true,
        parameters: build_new_parameters(
            extracted.template,
            AuthoringValues {
                search_roi: roi,
                thresholds,
                match_parameters: MatchParameters {
                    maximum_translation_x_px: 15,
                    maximum_translation_y_px: 15,
                    maximum_rotation_deg: 5.0,
                    maximum_match_distance: 3.0,
                    minimum_edge_coverage: 0.77,
                    maximum_missing_ratio: 0.23,
                },
            },
        )
        .unwrap(),
    });
    config.decision_rule = DecisionRule::AlwaysPass;
    config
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
    let binding = marked::binding("main", "camera-0");
    let main = binding.channel_id.clone();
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
                expected: &[true_strike::app_controller::state::AppMode::ProductionMode],
            }
        )
    );

    let directory = support::temp_directory();
    let config_path = directory.path().join("production.json");
    support::write_utf8(
        &config_path,
        include_str!("../../../tests/fixtures/config/core_documented_v3.json"),
    )
    .unwrap();
    assert!(matches!(
        application
            .client
            .enter_production_mode(
                config_path.clone(),
                pairing(&application, &config_path).await,
                vec![binding.into()]
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    assert_eq!(
        application.client.start_production_inspection().await,
        StartProductionInspectionResponse::NoFrame(main.clone())
    );

    gate.publish();
    while application.latest_frame.latest(&main).is_none() {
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
            presentation.frame_set().get(&main).unwrap().frame_id(),
            presentation.metadata().frame_ids()[&main]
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
        assert_eq!(output.channels[0].stage_outputs.len(), 1);
        assert_eq!(
            output.channels[0].stage_outputs[0].stage_id.as_str(),
            "color_check"
        );
        assert_eq!(output.channels[0].stage_outputs[0].output.fields.len(), 11);
        assert_eq!(output.channels[0].measurements.len(), 10);
        assert!(
            output.channels[0]
                .measurements
                .iter()
                .all(|measurement| measurement.stage_id.as_str() == "color_check")
        );
        assert!(matches!(
            output.channels[0].visualization,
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

#[tokio::test]
async fn accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives() {
    let binding = marked::binding("main", "camera-0");
    let main = binding.channel_id.clone();
    let gate = FrameGate::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(MixedFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let config_path = directory.path().join("mixed-plan.json");
    let registry =
        OperatorRegistry::formal(true_strike::config::INSPECTION_CANCELLATION_GRACE_PERIOD);
    let accepted_config = mixed_config();
    std::fs::write(&config_path, encode(&accepted_config, &registry).unwrap()).unwrap();
    assert!(matches!(
        application
            .client
            .enter_production_mode(
                config_path.clone(),
                pairing(&application, &config_path).await,
                vec![binding.into()]
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));

    gate.publish();
    while application.latest_frame.latest(&main).is_none() {
        tokio::task::yield_now().await;
    }
    let StartProductionInspectionResponse::InspectionAccepted(accepted) =
        application.client.start_production_inspection().await
    else {
        panic!("mixed inspection must be accepted");
    };

    let mut changed_source = accepted_config.clone();
    changed_source.channels[0].stages[0].display_name = "Changed color".into();
    changed_source.channels[0].stages[1].display_name = "Changed shape".into();
    changed_source.channels[0].stages.reverse();
    std::fs::write(&config_path, encode(&changed_source, &registry).unwrap()).unwrap();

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

    while application.latest_frame.latest(&main).unwrap().frame_id() == accepted.frame_ids()[&main]
    {
        tokio::task::yield_now().await;
    }

    let snapshot = application.snapshots.borrow();
    let Screen::Production(production) = &snapshot.screen else {
        panic!("Production expected");
    };
    let presentation = production.presentation.as_ref().unwrap();
    assert_eq!(presentation.metadata(), &accepted);
    assert_eq!(
        presentation.frame_set().get(&main).unwrap().frame_id(),
        accepted.frame_ids()[&main]
    );
    assert_ne!(
        application.latest_frame.latest(&main).unwrap().frame_id(),
        accepted.frame_ids()[&main],
        "camera must have advanced Latest Frame after acceptance"
    );
    assert_eq!(
        presentation
            .stage_identities()
            .iter()
            .map(|identity| (identity.stage_id().as_str(), identity.display_name()))
            .collect::<Vec<_>>(),
        [
            ("color_check", "Accepted color"),
            ("shape_check", "Accepted shape")
        ]
    );

    let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
        unreachable!();
    };
    assert_eq!(
        output.channels[0]
            .stage_outputs
            .iter()
            .map(|stage| stage.stage_id.as_str())
            .collect::<Vec<_>>(),
        ["color_check", "shape_check"]
    );
    let Visualization::Primitives(primitives) = &output.channels[0].visualization else {
        panic!("shape primitives expected");
    };
    assert_eq!(primitives.len(), 4);
    assert_eq!(
        primitives
            .iter()
            .map(|primitive| primitive.semantic)
            .collect::<Vec<_>>(),
        [
            VisualizationSemantic::SearchRegion,
            VisualizationSemantic::ExpectedTemplate,
            VisualizationSemantic::BestMatch,
            VisualizationSemantic::MissingTemplate,
        ]
    );
    assert!(primitives.iter().all(|primitive| {
        primitive.source_stage_id.as_str() == "shape_check"
            && match &primitive.geometry {
                VisualizationGeometry::PixelRect(rect) => {
                    rect.x().get() >= 0.0
                        && rect.y().get() >= 0.0
                        && rect.x().get() + rect.width().get() <= 1280.0
                        && rect.y().get() + rect.height().get() <= 720.0
                }
                VisualizationGeometry::PixelPointSet(points) => {
                    points.points().iter().all(|point| {
                        point.x().get() >= 0.0
                            && point.x().get() < 1280.0
                            && point.y().get() >= 0.0
                            && point.y().get() < 720.0
                    })
                }
            }
    }));
    drop(snapshot);

    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
