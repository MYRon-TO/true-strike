//! Closed, structured GUI model for v1 decision expressions.

use crate::{
    domain::id::{DecisionFieldId, StageId},
    scheme::{ComparisonOperator, DecisionRule, Expression, ExpressionValue, FiniteF64},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiteralKind {
    Bool,
    Int64,
    Float64,
    String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressionNodeKind {
    Literal,
    StageOutputRef,
    Not,
    And,
    Or,
    Compare,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpressionNodeForm {
    Literal {
        kind: LiteralKind,
        value: String,
    },
    StageOutputRef {
        stage_id: String,
        field_id: String,
    },
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
    Compare {
        operator: ComparisonOperator,
        left: Box<Self>,
        right: Box<Self>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecisionRuleForm {
    AlwaysPass,
    AlwaysFail,
    Expression(ExpressionNodeForm),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpressionFormError(pub &'static str);

impl Default for ExpressionNodeForm {
    fn default() -> Self {
        Self::Literal {
            kind: LiteralKind::Bool,
            value: "false".into(),
        }
    }
}

impl DecisionRuleForm {
    pub fn from_rule(rule: &DecisionRule) -> Self {
        match rule {
            DecisionRule::AlwaysPass => Self::AlwaysPass,
            DecisionRule::AlwaysFail => Self::AlwaysFail,
            DecisionRule::Expression(expression) => {
                Self::Expression(ExpressionNodeForm::from_expression(expression))
            }
        }
    }

    pub fn build(&self) -> Result<DecisionRule, ExpressionFormError> {
        Ok(match self {
            Self::AlwaysPass => DecisionRule::AlwaysPass,
            Self::AlwaysFail => DecisionRule::AlwaysFail,
            Self::Expression(expression) => DecisionRule::Expression(expression.build()?),
        })
    }
}

impl ExpressionNodeForm {
    pub fn from_expression(expression: &Expression) -> Self {
        match expression {
            Expression::Literal(value) => match value {
                ExpressionValue::Bool(value) => Self::Literal {
                    kind: LiteralKind::Bool,
                    value: value.to_string(),
                },
                ExpressionValue::Int64(value) => Self::Literal {
                    kind: LiteralKind::Int64,
                    value: value.to_string(),
                },
                ExpressionValue::Float64(value) => Self::Literal {
                    kind: LiteralKind::Float64,
                    value: value.get().to_string(),
                },
                ExpressionValue::String(value) => Self::Literal {
                    kind: LiteralKind::String,
                    value: value.clone(),
                },
            },
            Expression::StageOutputRef { stage_id, field_id } => Self::StageOutputRef {
                stage_id: stage_id.as_str().into(),
                field_id: field_id.as_str().into(),
            },
            Expression::Not(value) => Self::Not(Box::new(Self::from_expression(value))),
            Expression::And(values) => {
                Self::And(values.iter().map(Self::from_expression).collect())
            }
            Expression::Or(values) => Self::Or(values.iter().map(Self::from_expression).collect()),
            Expression::Compare {
                operator,
                left,
                right,
            } => Self::Compare {
                operator: *operator,
                left: Box::new(Self::from_expression(left)),
                right: Box::new(Self::from_expression(right)),
            },
        }
    }

    pub fn build(&self) -> Result<Expression, ExpressionFormError> {
        Ok(match self {
            Self::Literal { kind, value } => Expression::Literal(match kind {
                LiteralKind::Bool => ExpressionValue::Bool(
                    value
                        .parse()
                        .map_err(|_| ExpressionFormError("Bool literal must be true or false"))?,
                ),
                LiteralKind::Int64 => ExpressionValue::Int64(
                    value
                        .parse()
                        .map_err(|_| ExpressionFormError("Int64 literal is invalid"))?,
                ),
                LiteralKind::Float64 => ExpressionValue::Float64(
                    value
                        .parse::<f64>()
                        .ok()
                        .and_then(FiniteF64::new)
                        .ok_or(ExpressionFormError("Float64 literal must be finite"))?,
                ),
                LiteralKind::String => {
                    if value.chars().count() > 256 {
                        return Err(ExpressionFormError(
                            "String literal exceeds 256 Unicode scalar values",
                        ));
                    }
                    ExpressionValue::String(value.clone())
                }
            }),
            Self::StageOutputRef { stage_id, field_id } => Expression::StageOutputRef {
                stage_id: StageId::new(stage_id.clone())
                    .map_err(|_| ExpressionFormError("StageId is invalid"))?,
                field_id: DecisionFieldId::new(field_id.clone())
                    .map_err(|_| ExpressionFormError("DecisionFieldId is invalid"))?,
            },
            Self::Not(value) => Expression::Not(Box::new(value.build()?)),
            Self::And(values) => Expression::And(build_many(values)?),
            Self::Or(values) => Expression::Or(build_many(values)?),
            Self::Compare {
                operator,
                left,
                right,
            } => Expression::Compare {
                operator: *operator,
                left: Box::new(left.build()?),
                right: Box::new(right.build()?),
            },
        })
    }

    pub fn summary(&self) -> &'static str {
        match self {
            Self::Literal { .. } => "Literal",
            Self::StageOutputRef { .. } => "StageOutputRef",
            Self::Not(_) => "Not",
            Self::And(_) => "And",
            Self::Or(_) => "Or",
            Self::Compare { .. } => "Compare",
        }
    }

    pub fn node(&self, path: &[usize]) -> Option<&Self> {
        let Some((&head, tail)) = path.split_first() else {
            return Some(self);
        };
        self.child(head)?.node(tail)
    }

    pub fn node_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        let Some((&head, tail)) = path.split_first() else {
            return Some(self);
        };
        self.child_mut(head)?.node_mut(tail)
    }

    pub fn replace_at(&mut self, path: &[usize], kind: ExpressionNodeKind) -> bool {
        let Some(target) = self.node_mut(path) else {
            return false;
        };
        *target = Self::new_kind(kind);
        true
    }

    pub fn add_operand_at(&mut self, path: &[usize]) -> bool {
        match self.node_mut(path) {
            Some(Self::And(operands) | Self::Or(operands)) if operands.len() < 64 => {
                operands.push(Self::default());
                true
            }
            _ => false,
        }
    }

    pub fn remove_operand_at(&mut self, path: &[usize], index: usize) -> bool {
        match self.node_mut(path) {
            Some(Self::And(operands) | Self::Or(operands))
                if operands.len() > 2 && index < operands.len() =>
            {
                operands.remove(index);
                true
            }
            _ => false,
        }
    }

    fn new_kind(kind: ExpressionNodeKind) -> Self {
        match kind {
            ExpressionNodeKind::Literal => Self::default(),
            ExpressionNodeKind::StageOutputRef => Self::StageOutputRef {
                stage_id: String::new(),
                field_id: String::new(),
            },
            ExpressionNodeKind::Not => Self::Not(Box::default()),
            ExpressionNodeKind::And => Self::And(vec![Self::default(), Self::default()]),
            ExpressionNodeKind::Or => Self::Or(vec![Self::default(), Self::default()]),
            ExpressionNodeKind::Compare => Self::Compare {
                operator: ComparisonOperator::Eq,
                left: Box::default(),
                right: Box::default(),
            },
        }
    }

    fn child(&self, index: usize) -> Option<&Self> {
        match self {
            Self::Not(operand) if index == 0 => Some(operand),
            Self::And(operands) | Self::Or(operands) => operands.get(index),
            Self::Compare { left, .. } if index == 0 => Some(left),
            Self::Compare { right, .. } if index == 1 => Some(right),
            _ => None,
        }
    }

    fn child_mut(&mut self, index: usize) -> Option<&mut Self> {
        match self {
            Self::Not(operand) if index == 0 => Some(operand),
            Self::And(operands) | Self::Or(operands) => operands.get_mut(index),
            Self::Compare { left, .. } if index == 0 => Some(left),
            Self::Compare { right, .. } if index == 1 => Some(right),
            _ => None,
        }
    }
}

fn build_many(values: &[ExpressionNodeForm]) -> Result<Vec<Expression>, ExpressionFormError> {
    if !(2..=64).contains(&values.len()) {
        return Err(ExpressionFormError("And/Or require 2 to 64 operands"));
    }
    values.iter().map(ExpressionNodeForm::build).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_closed_expression_nodes_and_operators_build_without_text_dsl() {
        let reference = ExpressionNodeForm::StageOutputRef {
            stage_id: "stage".into(),
            field_id: "matched".into(),
        };
        let logical = ExpressionNodeForm::And(vec![
            reference.clone(),
            ExpressionNodeForm::Not(Box::default()),
        ]);
        assert!(logical.build().is_ok());
        assert!(
            ExpressionNodeForm::Or(vec![
                ExpressionNodeForm::default(),
                ExpressionNodeForm::default()
            ])
            .build()
            .is_ok()
        );
        for operator in [
            ComparisonOperator::Eq,
            ComparisonOperator::Ne,
            ComparisonOperator::Lt,
            ComparisonOperator::Le,
            ComparisonOperator::Gt,
            ComparisonOperator::Ge,
        ] {
            assert!(
                ExpressionNodeForm::Compare {
                    operator,
                    left: Box::new(ExpressionNodeForm::Literal {
                        kind: LiteralKind::Int64,
                        value: "1".into()
                    }),
                    right: Box::new(ExpressionNodeForm::Literal {
                        kind: LiteralKind::Int64,
                        value: "2".into()
                    })
                }
                .build()
                .is_ok()
            );
        }
    }

    #[test]
    fn rule_round_trip_preserves_structure() {
        let rule = DecisionRule::Expression(Expression::Not(Box::new(Expression::Literal(
            ExpressionValue::Bool(true),
        ))));
        assert_eq!(DecisionRuleForm::from_rule(&rule).build().unwrap(), rule);
    }

    #[test]
    fn invalid_local_values_do_not_produce_ast() {
        assert!(
            ExpressionNodeForm::Literal {
                kind: LiteralKind::Float64,
                value: "NaN".into()
            }
            .build()
            .is_err()
        );
        assert!(ExpressionNodeForm::And(vec![]).build().is_err());
    }

    #[test]
    fn prefix_tree_paths_replace_and_resize_nested_nodes() {
        let mut root = ExpressionNodeForm::default();
        assert!(root.replace_at(&[], ExpressionNodeKind::And));
        assert!(root.replace_at(&[0], ExpressionNodeKind::Not));
        assert!(root.replace_at(&[0, 0], ExpressionNodeKind::StageOutputRef));
        assert!(root.add_operand_at(&[]));
        assert_eq!(
            match &root {
                ExpressionNodeForm::And(values) => values.len(),
                _ => 0,
            },
            3
        );
        assert!(root.remove_operand_at(&[], 2));
        assert!(matches!(
            root.node(&[0, 0]),
            Some(ExpressionNodeForm::StageOutputRef { .. })
        ));
        assert!(
            root.build().is_err(),
            "blank structured references remain local errors"
        );
    }
}
