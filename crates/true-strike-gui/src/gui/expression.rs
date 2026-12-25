//! Closed, structured GUI model for v1 decision expressions.

use crate::{
    domain::id::{ChannelId, DecisionFieldId, StageId},
    scheme::{
        ComparisonOperator, DecisionRule, Expression, ExpressionType, ExpressionValue, FiniteF64,
    },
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

/// The type constraint used when offering stage-output references at an expression node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateTypeConstraint {
    Any,
    Exact(ExpressionType),
    Numeric,
}

impl CandidateTypeConstraint {
    #[must_use]
    pub fn accepts(self, value_type: ExpressionType) -> bool {
        match self {
            Self::Any => true,
            Self::Exact(expected) => value_type == expected,
            Self::Numeric => matches!(value_type, ExpressionType::Int64 | ExpressionType::Float64),
        }
    }
}

/// A local expression-context problem that prevents a meaningful candidate query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateTypeConstraintError {
    InvalidPath,
    OrderingRequiresNumeric(ExpressionType),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StageOutputRefForm {
    /// Local to this node until a StageId identifies the channel.
    pub pending_channel_id: Option<ChannelId>,
    pub stage_id: Option<StageId>,
    pub field_id: Option<DecisionFieldId>,
}

impl StageOutputRefForm {
    pub fn select_stage(&mut self, stage_id: StageId) {
        self.pending_channel_id = None;
        if self.stage_id.as_ref() != Some(&stage_id) {
            self.stage_id = Some(stage_id);
            self.field_id = None;
        }
    }

    pub fn select_field(&mut self, field_id: DecisionFieldId) {
        self.field_id = Some(field_id);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpressionNodeForm {
    Literal {
        kind: LiteralKind,
        value: String,
    },
    StageOutputRef {
        reference: StageOutputRefForm,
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
    /// Calculates the constraint at `path` without performing complete expression validation.
    ///
    /// `reference_type` is intentionally local: an unresolved or invalid reference returns
    /// `None` and therefore never gets guessed as a particular type.
    pub fn candidate_type_constraint(
        &self,
        path: &[usize],
        reference_type: impl Fn(&StageId, &DecisionFieldId) -> Option<ExpressionType> + Copy,
    ) -> Result<CandidateTypeConstraint, CandidateTypeConstraintError> {
        constraint_at(
            self,
            path,
            CandidateTypeConstraint::Exact(ExpressionType::Bool),
            reference_type,
        )
    }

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
                reference: StageOutputRefForm {
                    pending_channel_id: None,
                    stage_id: Some(stage_id.clone()),
                    field_id: Some(field_id.clone()),
                },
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
                        .map_err(|_| ExpressionFormError("Bool 字面量必须是 true 或 false"))?,
                ),
                LiteralKind::Int64 => ExpressionValue::Int64(
                    value
                        .parse()
                        .map_err(|_| ExpressionFormError("Int64 字面量格式无效"))?,
                ),
                LiteralKind::Float64 => ExpressionValue::Float64(
                    value
                        .parse::<f64>()
                        .ok()
                        .and_then(FiniteF64::new)
                        .ok_or(ExpressionFormError("Float64 字面量必须是有限数值"))?,
                ),
                LiteralKind::String => {
                    if value.chars().count() > 256 {
                        return Err(ExpressionFormError(
                            "String 字面量不能超过 256 个 Unicode 标量值",
                        ));
                    }
                    ExpressionValue::String(value.clone())
                }
            }),
            Self::StageOutputRef { reference } => Expression::StageOutputRef {
                stage_id: reference
                    .stage_id
                    .clone()
                    .ok_or(ExpressionFormError("阶段输出引用必须先选择阶段"))?,
                field_id: reference
                    .field_id
                    .clone()
                    .ok_or(ExpressionFormError("阶段输出引用必须先选择字段"))?,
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

    pub fn kind(&self) -> ExpressionNodeKind {
        match self {
            Self::Literal { .. } => ExpressionNodeKind::Literal,
            Self::StageOutputRef { .. } => ExpressionNodeKind::StageOutputRef,
            Self::Not(_) => ExpressionNodeKind::Not,
            Self::And(_) => ExpressionNodeKind::And,
            Self::Or(_) => ExpressionNodeKind::Or,
            Self::Compare { .. } => ExpressionNodeKind::Compare,
        }
    }

    pub fn children(&self) -> impl Iterator<Item = &Self> {
        (0..).map_while(|index| self.child(index))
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
                reference: StageOutputRefForm::default(),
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
        return Err(ExpressionFormError("And/Or 需要 2 至 64 个操作数"));
    }
    values.iter().map(ExpressionNodeForm::build).collect()
}

fn constraint_at(
    node: &ExpressionNodeForm,
    path: &[usize],
    expected: CandidateTypeConstraint,
    reference_type: impl Fn(&StageId, &DecisionFieldId) -> Option<ExpressionType> + Copy,
) -> Result<CandidateTypeConstraint, CandidateTypeConstraintError> {
    if path.is_empty() {
        return Ok(expected);
    }

    let (&index, remainder) = path
        .split_first()
        .ok_or(CandidateTypeConstraintError::InvalidPath)?;
    match node {
        ExpressionNodeForm::Not(operand) if index == 0 => constraint_at(
            operand,
            remainder,
            CandidateTypeConstraint::Exact(ExpressionType::Bool),
            reference_type,
        ),
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => operands
            .get(index)
            .ok_or(CandidateTypeConstraintError::InvalidPath)
            .and_then(|operand| {
                constraint_at(
                    operand,
                    remainder,
                    CandidateTypeConstraint::Exact(ExpressionType::Bool),
                    reference_type,
                )
            }),
        ExpressionNodeForm::Compare {
            operator,
            left,
            right,
        } => {
            let sibling = match index {
                0 => right.as_ref(),
                1 => left.as_ref(),
                _ => return Err(CandidateTypeConstraintError::InvalidPath),
            };
            let constraint = match operator {
                ComparisonOperator::Eq | ComparisonOperator::Ne => {
                    known_type(sibling, reference_type)
                        .map_or(CandidateTypeConstraint::Any, CandidateTypeConstraint::Exact)
                }
                ComparisonOperator::Lt
                | ComparisonOperator::Le
                | ComparisonOperator::Gt
                | ComparisonOperator::Ge => match known_type(sibling, reference_type) {
                    Some(ExpressionType::Int64) => {
                        CandidateTypeConstraint::Exact(ExpressionType::Int64)
                    }
                    Some(ExpressionType::Float64) => {
                        CandidateTypeConstraint::Exact(ExpressionType::Float64)
                    }
                    Some(value_type) => {
                        return Err(CandidateTypeConstraintError::OrderingRequiresNumeric(
                            value_type,
                        ));
                    }
                    None => CandidateTypeConstraint::Numeric,
                },
            };
            if remainder.is_empty() {
                Ok(constraint)
            } else {
                let child = match index {
                    0 => left.as_ref(),
                    1 => right.as_ref(),
                    _ => unreachable!(),
                };
                constraint_at(child, remainder, constraint, reference_type)
            }
        }
        ExpressionNodeForm::Not(_) => Err(CandidateTypeConstraintError::InvalidPath),
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. } => {
            Err(CandidateTypeConstraintError::InvalidPath)
        }
    }
}

fn known_type(
    node: &ExpressionNodeForm,
    reference_type: impl Fn(&StageId, &DecisionFieldId) -> Option<ExpressionType> + Copy,
) -> Option<ExpressionType> {
    match node {
        ExpressionNodeForm::Literal { kind, .. } => Some(match kind {
            LiteralKind::Bool => ExpressionType::Bool,
            LiteralKind::Int64 => ExpressionType::Int64,
            LiteralKind::Float64 => ExpressionType::Float64,
            LiteralKind::String => ExpressionType::String,
        }),
        ExpressionNodeForm::StageOutputRef { reference } => reference
            .stage_id
            .as_ref()
            .zip(reference.field_id.as_ref())
            .and_then(|(stage_id, field_id)| reference_type(stage_id, field_id)),
        ExpressionNodeForm::Not(_) | ExpressionNodeForm::And(_) | ExpressionNodeForm::Or(_) => {
            Some(ExpressionType::Bool)
        }
        ExpressionNodeForm::Compare { .. } => Some(ExpressionType::Bool),
    }
}

#[cfg(test)]
#[path = "expression_tests.rs"]
mod tests;
