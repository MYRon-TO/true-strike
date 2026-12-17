//! Declarative v3 scheme configuration and decision-expression model.

use crate::domain::id::{ChannelId, DecisionFieldId, OperatorId, SchemeId, StageId};

#[derive(Clone, Debug, PartialEq)]
pub struct InspectionSchemeConfig {
    pub scheme_id: SchemeId,
    pub revision: u64,
    pub name: String,
    pub channels: Vec<ChannelConfig>,
    pub decision_rule: DecisionRule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelConfig {
    pub channel_id: ChannelId,
    pub display_name: String,
    pub stages: Vec<StageConfig>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageConfig {
    pub stage_id: StageId,
    pub display_name: String,
    pub operator_id: OperatorId,
    pub enabled: bool,
    pub parameters: ParameterValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DraftMutation {
    SetName(String),
    InsertChannel {
        channel_id: ChannelId,
        display_name: String,
        before_channel_id: Option<ChannelId>,
    },
    RemoveChannel(ChannelId),
    MoveChannel {
        channel_id: ChannelId,
        before_channel_id: Option<ChannelId>,
    },
    SetChannelDisplayName {
        channel_id: ChannelId,
        display_name: String,
    },
    InsertStage {
        channel_id: ChannelId,
        before_stage_id: Option<StageId>,
        stage: StageConfig,
    },
    RemoveStage(StageId),
    MoveStage {
        stage_id: StageId,
        before_stage_id: Option<StageId>,
    },
    SetStageEnabled {
        stage_id: StageId,
        enabled: bool,
    },
    SetStageDisplayName {
        stage_id: StageId,
        display_name: String,
    },
    ReplaceStageDefinition {
        stage_id: StageId,
        operator_id: OperatorId,
        parameters: ParameterValue,
    },
    ReplaceStageParameters {
        stage_id: StageId,
        parameters: ParameterValue,
    },
    SetDecisionRule(DecisionRule),
}

pub use crate::execution_contracts::FiniteF64;

#[derive(Clone, Debug, PartialEq)]
pub enum ParameterValue {
    Null,
    Bool(bool),
    Int64(i64),
    Float64(FiniteF64),
    String(String),
    Array(Vec<ParameterValue>),
    Object(Vec<(String, ParameterValue)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecisionRule {
    AlwaysPass,
    AlwaysFail,
    Expression(Expression),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExpressionValue {
    Bool(bool),
    Int64(i64),
    Float64(FiniteF64),
    String(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expression {
    Literal(ExpressionValue),
    StageOutputRef {
        stage_id: StageId,
        field_id: DecisionFieldId,
    },
    Not(Box<Expression>),
    And(Vec<Expression>),
    Or(Vec<Expression>),
    Compare {
        operator: ComparisonOperator,
        left: Box<Expression>,
        right: Box<Expression>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonOperator {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

pub use crate::execution_contracts::ExpressionType;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrays_objects_stages_and_operands_preserve_order() {
        let object = ParameterValue::Object(vec![
            ("z".into(), ParameterValue::Int64(1)),
            ("a".into(), ParameterValue::Int64(2)),
        ]);
        let ParameterValue::Object(fields) = object else {
            panic!("object expected");
        };
        assert_eq!(fields[0].0, "z");
        assert_eq!(fields[1].0, "a");

        let expression = Expression::And(vec![
            Expression::Literal(ExpressionValue::Bool(true)),
            Expression::Literal(ExpressionValue::Bool(false)),
        ]);
        let Expression::And(operands) = expression else {
            panic!("and expected");
        };
        assert_eq!(
            operands[0],
            Expression::Literal(ExpressionValue::Bool(true))
        );
    }

    #[test]
    fn floating_values_can_only_be_finite() {
        assert_eq!(FiniteF64::new(1.5).map(FiniteF64::get), Some(1.5));
        assert_eq!(FiniteF64::new(f64::NAN), None);
        assert_eq!(FiniteF64::new(f64::INFINITY), None);
    }

    #[test]
    fn closed_variants_expose_structural_data() {
        let expression = Expression::Compare {
            operator: ComparisonOperator::Eq,
            left: Box::new(Expression::Literal(ExpressionValue::Int64(1))),
            right: Box::new(Expression::Literal(ExpressionValue::Int64(1))),
        };
        assert!(matches!(
            expression,
            Expression::Compare {
                operator: ComparisonOperator::Eq,
                ..
            }
        ));
        assert_eq!(ExpressionType::String, ExpressionType::String);
    }
}
