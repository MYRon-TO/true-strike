use super::*;

use std::sync::{Condvar, Mutex};

use crate::{
    app_controller::state::{EditMode, Home},
    scheme::NormalizedRoi,
    shape::{
        preprocess::{
            EdgeThresholds, ExtractionError, ExtractionOutcome, ShapeExtraction as Extraction,
            ShapeTemplateBounds,
        },
        template::{EdgePoint, ShapeTemplate, TemplateError},
    },
};

#[derive(Clone)]
struct FixedShapeExtraction(ExtractionOutcome);

const SHAPE_STAGE: &[u8] = br#"{
    "format_version":3,"scheme_id":"shape","revision":1,"name":"Shape",
    "channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"shape","display_name":"Shape","operator_id":"shape_template_match","enabled":true,
    "parameters":{"roi":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"target":{"h_deg":0.0,"s":0.0,"v":0.0},"tolerance":{"h_deg":15.0,"s":0.1,"v":0.1}}}]}],
    "decision_rule":{"kind":"always_pass"}
}"#;

impl ShapeExtraction for FixedShapeExtraction {
    fn extract(&self, _: &Frame, _: NormalizedRoi, _: EdgeThresholds) -> ExtractionOutcome {
        self.0.clone()
    }
}

struct RecordingShapeExtraction {
    calls: Arc<Mutex<Vec<(NormalizedRoi, EdgeThresholds)>>>,
}

impl ShapeExtraction for RecordingShapeExtraction {
    fn extract(
        &self,
        _: &Frame,
        roi: NormalizedRoi,
        thresholds: EdgeThresholds,
    ) -> ExtractionOutcome {
        self.calls.lock().unwrap().push((roi, thresholds));
        ExtractionOutcome::Completed(extraction())
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

impl Gate {
    fn arrive_and_wait(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        while !state.1 {
            state = self.changed.wait(state).unwrap();
        }
    }

    async fn wait_started(&self) {
        while !self.state.lock().unwrap().0 {
            tokio::task::yield_now().await;
        }
    }

    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}

struct ControlledShapeExtraction {
    gate: Arc<Gate>,
    panic: bool,
}

impl ShapeExtraction for ControlledShapeExtraction {
    fn extract(&self, _: &Frame, _: NormalizedRoi, _: EdgeThresholds) -> ExtractionOutcome {
        self.gate.arrive_and_wait();
        assert!(!self.panic, "injected shape extraction panic");
        ExtractionOutcome::Completed(extraction())
    }
}

fn controlled(panic: bool) -> (Arc<dyn ShapeExtraction>, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    (
        Arc::new(ControlledShapeExtraction {
            gate: Arc::clone(&gate),
            panic,
        }),
        gate,
    )
}

fn roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.1,
        y: 0.2,
        width: 0.5,
        height: 0.6,
    }
}

fn preprocessing() -> ShapePreprocessing {
    ShapePreprocessing {
        low_threshold: 40,
        high_threshold: 80,
    }
}

pub(super) fn extraction() -> Extraction {
    let points = (0..32).map(|x| EdgePoint { x, y: 0 }).collect();
    Extraction {
        template: ShapeTemplate::new(32, 1, points).unwrap(),
        template_bounds: ShapeTemplateBounds {
            min_x: 0,
            min_y: 0,
            max_x: 31,
            max_y: 0,
        },
        edge_count: 32,
        edge_density: 1.0,
        raw_edge_count: 40,
        border_filtered_edge_count: 8,
        border_filtered_edge_ratio: 0.2,
    }
}

fn response_for(outcome: ExtractionOutcome) -> ExtractShapeTemplateResponse {
    super::driver::shape_response(
        outcome,
        crate::domain::id::ModeSessionIdGenerator::new().next(),
        3,
        main_channel(),
        None,
        roi(),
        preprocessing(),
        frame(8),
    )
}

mod completion;
mod extraction_tests;
mod mapping;
