//! Pure values returned by inspection execution.

use crate::domain::id::{OperatorId, StageId, StageOutputFieldId};
use crate::scheme::{model::FiniteF64, registry::StageOutputType};

/// The terminal outcome of one synchronous Inspection Core invocation.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectionCoreOutcome {
    Completed(InspectionCoreOutput),
    Failed(InspectionError),
    Cancelled,
}

/// Business output produced only by a completed inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionCoreOutput {
    pub decision: InspectionDecision,
    pub stage_outputs: Vec<OrderedStageOutput>,
    pub measurements: Vec<Measurement>,
    pub defects: Vec<Defect>,
    pub visualization: Visualization,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InspectionDecision {
    Pass,
    Fail,
}

/// The closed kind of decision rule being evaluated, without retaining its AST.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecisionRuleKind {
    AlwaysPass,
    AlwaysFail,
    Expression,
}

/// A stable execution failure. Diagnostics are informational and must not be branched on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InspectionError {
    OperatorExecutionFailed {
        stage_id: StageId,
        operator_id: OperatorId,
        code: String,
        diagnostic: String,
    },
    DecisionEvaluationFailed {
        decision_rule_kind: DecisionRuleKind,
        code: String,
        diagnostic: String,
    },
}

/// A closed value that can occur in a stage output field.
#[derive(Clone, Debug, PartialEq)]
pub enum StageOutputValue {
    Bool(bool),
    Int64(i64),
    Float64(FiniteF64),
    String(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageOutputField {
    pub field_id: StageOutputFieldId,
    pub value: StageOutputValue,
}

/// An immutable nominal output whose field order is descriptor order.
#[derive(Clone, Debug, PartialEq)]
pub struct StageOutput {
    pub output_type: StageOutputType,
    pub fields: Vec<StageOutputField>,
}

/// Numeric measurement values remain closed and do not implicitly convert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeasurementValue {
    Int64(i64),
    Float64(FiniteF64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeasurementUnit {
    Unitless,
    Degrees,
    Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    pub stage_id: StageId,
    pub field_id: StageOutputFieldId,
    pub value: MeasurementValue,
    pub unit: MeasurementUnit,
}

/// v1 reserves only the source boundary; formal operators do not invent defects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Defect {
    pub stage_id: StageId,
}

/// A completed stage output paired with its stable plan identity.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderedStageOutput {
    pub stage_id: StageId,
    pub output: StageOutput,
}

pub const MAX_PIXEL_POINT_SET_ELEMENTS: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationSemantic {
    SearchRegion,
    ExpectedTemplate,
    BestMatch,
    MissingTemplate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationGeometryKind {
    PixelRect,
    PixelPointSet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationCoordinateSystem {
    FramePixelTopLeftV1,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelPoint {
    x: FiniteF64,
    y: FiniteF64,
}

impl PixelPoint {
    #[must_use]
    pub fn new(x: FiniteF64, y: FiniteF64, frame: &crate::domain::frame::Frame) -> Option<Self> {
        let width = f64::from(frame.image().width().get());
        let height = f64::from(frame.image().height().get());
        (x.get() >= 0.0 && y.get() >= 0.0 && x.get() < width && y.get() < height)
            .then_some(Self { x, y })
    }

    #[must_use]
    pub const fn x(self) -> FiniteF64 {
        self.x
    }
    #[must_use]
    pub const fn y(self) -> FiniteF64 {
        self.y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    x: FiniteF64,
    y: FiniteF64,
    width: FiniteF64,
    height: FiniteF64,
}

impl PixelRect {
    #[must_use]
    pub fn new(
        x: FiniteF64,
        y: FiniteF64,
        width: FiniteF64,
        height: FiniteF64,
        frame: &crate::domain::frame::Frame,
    ) -> Option<Self> {
        let right = x.get() + width.get();
        let bottom = y.get() + height.get();
        (x.get() >= 0.0
            && y.get() >= 0.0
            && width.get() > 0.0
            && height.get() > 0.0
            && right.is_finite()
            && bottom.is_finite()
            && right <= f64::from(frame.image().width().get())
            && bottom <= f64::from(frame.image().height().get()))
        .then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    #[must_use]
    pub const fn x(self) -> FiniteF64 {
        self.x
    }
    #[must_use]
    pub const fn y(self) -> FiniteF64 {
        self.y
    }
    #[must_use]
    pub const fn width(self) -> FiniteF64 {
        self.width
    }
    #[must_use]
    pub const fn height(self) -> FiniteF64 {
        self.height
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PixelPointSet(Vec<PixelPoint>);

impl PixelPointSet {
    #[must_use]
    pub fn new(points: Vec<PixelPoint>) -> Option<Self> {
        (points.len() <= MAX_PIXEL_POINT_SET_ELEMENTS).then_some(Self(points))
    }

    #[must_use]
    pub fn points(&self) -> &[PixelPoint] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VisualizationGeometry {
    PixelRect(PixelRect),
    PixelPointSet(PixelPointSet),
}

impl VisualizationGeometry {
    #[must_use]
    pub const fn kind(&self) -> VisualizationGeometryKind {
        match self {
            Self::PixelRect(_) => VisualizationGeometryKind::PixelRect,
            Self::PixelPointSet(_) => VisualizationGeometryKind::PixelPointSet,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisualizationPrimitive {
    pub source_stage_id: StageId,
    pub semantic: VisualizationSemantic,
    pub geometry: VisualizationGeometry,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Visualization {
    #[default]
    None,
    Primitives(Vec<VisualizationPrimitive>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage_id(value: &str) -> StageId {
        StageId::new(value).unwrap()
    }

    fn output(decision: InspectionDecision) -> InspectionCoreOutput {
        InspectionCoreOutput {
            decision,
            stage_outputs: Vec::new(),
            measurements: Vec::new(),
            defects: Vec::new(),
            visualization: Visualization::None,
        }
    }

    #[test]
    fn pass_fail_failed_and_cancelled_are_distinct() {
        let pass = InspectionCoreOutcome::Completed(output(InspectionDecision::Pass));
        let fail = InspectionCoreOutcome::Completed(output(InspectionDecision::Fail));
        let failed = InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed {
            stage_id: stage_id("color"),
            operator_id: OperatorId::new("color_mean_match").unwrap(),
            code: "operator.color_mean_match.execution.invalid_frame".into(),
            diagnostic: "test diagnostic".into(),
        });

        assert_ne!(pass, fail);
        assert_ne!(fail, failed);
        assert_ne!(failed, InspectionCoreOutcome::Cancelled);
    }

    #[test]
    fn decision_failure_carries_closed_rule_kind_and_minimal_context() {
        let failure = InspectionError::DecisionEvaluationFailed {
            decision_rule_kind: DecisionRuleKind::Expression,
            code: "decision_rule.evaluation.failed".into(),
            diagnostic: "test diagnostic".into(),
        };

        assert_eq!(
            failure,
            InspectionError::DecisionEvaluationFailed {
                decision_rule_kind: DecisionRuleKind::Expression,
                code: "decision_rule.evaluation.failed".into(),
                diagnostic: "test diagnostic".into(),
            }
        );
        assert_ne!(DecisionRuleKind::AlwaysPass, DecisionRuleKind::AlwaysFail);
        assert_ne!(DecisionRuleKind::AlwaysFail, DecisionRuleKind::Expression);
    }

    #[test]
    fn float_outputs_can_only_hold_finite_values() {
        assert!(FiniteF64::new(f64::NAN).is_none());
        assert!(FiniteF64::new(f64::INFINITY).is_none());
        assert_eq!(FiniteF64::new(-1.25).unwrap().get(), -1.25);
    }

    fn frame() -> crate::domain::frame::Frame {
        use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};
        crate::domain::frame::Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(4, 3, vec![0; 36]).unwrap(),
        )
    }

    #[test]
    fn visualization_values_enforce_frame_and_capacity_bounds() {
        let frame = frame();
        let finite = |value| FiniteF64::new(value).unwrap();
        assert!(
            PixelRect::new(finite(0.0), finite(0.0), finite(4.0), finite(3.0), &frame).is_some()
        );
        assert!(
            PixelRect::new(finite(-1.0), finite(0.0), finite(1.0), finite(1.0), &frame).is_none()
        );
        assert!(
            PixelRect::new(finite(0.0), finite(0.0), finite(0.0), finite(1.0), &frame).is_none()
        );
        assert!(
            PixelRect::new(finite(3.0), finite(0.0), finite(2.0), finite(1.0), &frame).is_none()
        );
        assert!(PixelPoint::new(finite(3.0), finite(2.0), &frame).is_some());
        assert!(PixelPoint::new(finite(4.0), finite(2.0), &frame).is_none());
        let point = PixelPoint::new(finite(0.0), finite(0.0), &frame).unwrap();
        assert!(PixelPointSet::new(vec![]).is_some());
        assert!(PixelPointSet::new(vec![point; MAX_PIXEL_POINT_SET_ELEMENTS]).is_some());
        assert!(PixelPointSet::new(vec![point; MAX_PIXEL_POINT_SET_ELEMENTS + 1]).is_none());
        assert!(FiniteF64::new(f64::NAN).is_none());
        assert!(FiniteF64::new(f64::INFINITY).is_none());
        assert_ne!(Visualization::None, Visualization::Primitives(vec![]));
    }

    #[test]
    fn stage_fields_and_measurements_preserve_stable_order() {
        let first = StageOutputFieldId::new("first").unwrap();
        let second = StageOutputFieldId::new("second").unwrap();
        let stage_output = StageOutput {
            output_type: StageOutputType("color_mean_match.output.v1".into()),
            fields: vec![
                StageOutputField {
                    field_id: first.clone(),
                    value: StageOutputValue::Int64(1),
                },
                StageOutputField {
                    field_id: second.clone(),
                    value: StageOutputValue::Float64(FiniteF64::new(2.0).unwrap()),
                },
            ],
        };
        assert_eq!(stage_output.fields[0].field_id, first);
        assert_eq!(stage_output.fields[1].field_id, second);
        assert_eq!(
            stage_output.output_type,
            StageOutputType("color_mean_match.output.v1".into())
        );

        let measurements = [
            Measurement {
                stage_id: stage_id("color"),
                field_id: StageOutputFieldId::new("mean_h").unwrap(),
                value: MeasurementValue::Float64(FiniteF64::new(10.0).unwrap()),
                unit: MeasurementUnit::Degrees,
            },
            Measurement {
                stage_id: stage_id("color"),
                field_id: StageOutputFieldId::new("pixel_count").unwrap(),
                value: MeasurementValue::Int64(4),
                unit: MeasurementUnit::Pixels,
            },
        ];
        assert_eq!(measurements[0].field_id.as_str(), "mean_h");
        assert_eq!(measurements[1].field_id.as_str(), "pixel_count");
    }
}
