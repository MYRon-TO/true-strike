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

/// v1 formal operators produce no visualization primitives.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Visualization {
    #[default]
    None,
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
