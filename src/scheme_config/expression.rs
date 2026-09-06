//! Deterministic structural and static checking for decision expressions.

use crate::domain::id::{DecisionFieldId, StageId};

use super::error::{
    ExpressionCheckError, ExpressionErrorCode, ExpressionPath, ExpressionPathSegment,
};
use super::model::{ComparisonOperator, Expression, ExpressionType, ExpressionValue};

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 1024;
const MAX_OPERANDS: usize = 64;
const MAX_STRING_SCALARS: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceTypeError {
    StageNotFound,
    StageDisabled,
    FieldNotFound,
}

pub trait ExpressionTypeEnvironment {
    fn reference_type(
        &self,
        stage_id: &StageId,
        field_id: &DecisionFieldId,
    ) -> Result<ExpressionType, ReferenceTypeError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldCheck {
    Complete(ExpressionType),
    PendingReferenceTypes,
}

pub fn check_expression_fields(
    expression: &Expression,
) -> Result<FieldCheck, ExpressionCheckError> {
    let mut checker = Checker {
        environment: None,
        nodes: 0,
    };
    checker
        .check(expression, ExpressionPath::root(), 1)
        .map(|ty| match ty {
            Some(ty) => FieldCheck::Complete(ty),
            None => FieldCheck::PendingReferenceTypes,
        })
}

pub fn check_expression(
    expression: &Expression,
    environment: &impl ExpressionTypeEnvironment,
) -> Result<(), ExpressionCheckError> {
    let mut checker = Checker {
        environment: Some(environment),
        nodes: 0,
    };
    let ty = checker.check(expression, ExpressionPath::root(), 1)?;
    if ty != Some(ExpressionType::Bool) {
        return Err(error(
            ExpressionPath::root(),
            ExpressionErrorCode::RootTypeMismatch,
            "expression root must have type Bool",
        ));
    }
    Ok(())
}

struct Checker<'a> {
    environment: Option<&'a dyn ExpressionTypeEnvironment>,
    nodes: usize,
}

impl Checker<'_> {
    fn check(
        &mut self,
        expression: &Expression,
        path: ExpressionPath,
        depth: usize,
    ) -> Result<Option<ExpressionType>, ExpressionCheckError> {
        if depth > MAX_DEPTH {
            return Err(error(
                path,
                ExpressionErrorCode::ExpressionTooDeep,
                "expression exceeds maximum depth of 64",
            ));
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(error(
                path,
                ExpressionErrorCode::ExpressionTooLarge,
                "expression exceeds maximum node count of 1024",
            ));
        }
        match expression {
            Expression::Literal(value) => self.literal(value, path),
            Expression::StageOutputRef { stage_id, field_id } => {
                self.reference(stage_id, field_id, path)
            }
            Expression::Not(operand) => {
                let operand_path = path.with(ExpressionPathSegment::Operand);
                let ty = self.check(operand, operand_path.clone(), depth + 1)?;
                require_type(ty, ExpressionType::Bool, operand_path)?;
                Ok(ty.map(|_| ExpressionType::Bool))
            }
            Expression::And(operands) | Expression::Or(operands) => {
                if !(2..=MAX_OPERANDS).contains(&operands.len()) {
                    return Err(error(
                        path.with(ExpressionPathSegment::Operator),
                        ExpressionErrorCode::InvalidArity,
                        "And and Or require 2 to 64 operands",
                    ));
                }
                let mut pending = false;
                for (index, operand) in operands.iter().enumerate() {
                    let operand_path = path
                        .clone()
                        .with_operand_at(index)
                        .expect("usize index must fit u64");
                    let ty = self.check(operand, operand_path.clone(), depth + 1)?;
                    pending |= ty.is_none();
                    require_type(ty, ExpressionType::Bool, operand_path)?;
                }
                Ok((!pending).then_some(ExpressionType::Bool))
            }
            Expression::Compare {
                operator,
                left,
                right,
            } => {
                let left_path = path.clone().with(ExpressionPathSegment::Left);
                let left_ty = self.check(left, left_path.clone(), depth + 1)?;
                let right_path = path.clone().with(ExpressionPathSegment::Right);
                let right_ty = self.check(right, right_path.clone(), depth + 1)?;
                if let (Some(left), Some(right)) = (left_ty, right_ty) {
                    if left != right {
                        return Err(error(
                            right_path,
                            ExpressionErrorCode::InvalidOperandType,
                            "comparison operands must have identical types",
                        ));
                    }
                    if !matches!(operator, ComparisonOperator::Eq | ComparisonOperator::Ne)
                        && !matches!(left, ExpressionType::Int64 | ExpressionType::Float64)
                    {
                        return Err(error(
                            path.with(ExpressionPathSegment::Operator),
                            ExpressionErrorCode::InvalidOperandType,
                            "ordering comparisons require numeric operands",
                        ));
                    }
                    Ok(Some(ExpressionType::Bool))
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn literal(
        &self,
        value: &ExpressionValue,
        path: ExpressionPath,
    ) -> Result<Option<ExpressionType>, ExpressionCheckError> {
        let ty = match value {
            ExpressionValue::Bool(_) => ExpressionType::Bool,
            ExpressionValue::Int64(_) => ExpressionType::Int64,
            ExpressionValue::Float64(value) => {
                if !value.get().is_finite() {
                    return Err(error(
                        path.with(ExpressionPathSegment::LiteralValue),
                        ExpressionErrorCode::InvalidLiteral,
                        "Float64 literal must be finite",
                    ));
                }
                ExpressionType::Float64
            }
            ExpressionValue::String(value) => {
                if value.chars().count() > MAX_STRING_SCALARS {
                    return Err(error(
                        path.with(ExpressionPathSegment::LiteralValue),
                        ExpressionErrorCode::InvalidLiteral,
                        "string literal exceeds 256 Unicode scalar values",
                    ));
                }
                ExpressionType::String
            }
        };
        Ok(Some(ty))
    }

    fn reference(
        &self,
        stage_id: &StageId,
        field_id: &DecisionFieldId,
        path: ExpressionPath,
    ) -> Result<Option<ExpressionType>, ExpressionCheckError> {
        let Some(environment) = self.environment else {
            return Ok(None);
        };
        environment
            .reference_type(stage_id, field_id)
            .map(Some)
            .map_err(|source| {
                let (segment, code, diagnostic) = match source {
                    ReferenceTypeError::StageNotFound => (
                        ExpressionPathSegment::ReferenceStageId,
                        ExpressionErrorCode::ReferenceStageNotFound,
                        "referenced stage was not found",
                    ),
                    ReferenceTypeError::StageDisabled => (
                        ExpressionPathSegment::ReferenceStageId,
                        ExpressionErrorCode::ReferenceStageDisabled,
                        "referenced stage is disabled",
                    ),
                    ReferenceTypeError::FieldNotFound => (
                        ExpressionPathSegment::ReferenceFieldId,
                        ExpressionErrorCode::ReferenceFieldNotFound,
                        "referenced field was not found",
                    ),
                };
                error(path.with(segment), code, diagnostic)
            })
    }
}

fn require_type(
    actual: Option<ExpressionType>,
    expected: ExpressionType,
    path: ExpressionPath,
) -> Result<(), ExpressionCheckError> {
    if actual.is_some_and(|actual| actual != expected) {
        Err(error(
            path,
            ExpressionErrorCode::InvalidOperandType,
            "operand has an invalid type",
        ))
    } else {
        Ok(())
    }
}

fn error(
    path: ExpressionPath,
    code: ExpressionErrorCode,
    diagnostic: &str,
) -> ExpressionCheckError {
    ExpressionCheckError {
        path,
        code,
        diagnostic: diagnostic.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::model::FiniteF64;

    fn lit(value: ExpressionValue) -> Expression {
        Expression::Literal(value)
    }
    fn reference() -> Expression {
        Expression::StageOutputRef {
            stage_id: StageId::new("stage").unwrap(),
            field_id: DecisionFieldId::new("field").unwrap(),
        }
    }

    struct Env(Result<ExpressionType, ReferenceTypeError>);
    impl ExpressionTypeEnvironment for Env {
        fn reference_type(
            &self,
            _: &StageId,
            _: &DecisionFieldId,
        ) -> Result<ExpressionType, ReferenceTypeError> {
            self.0
        }
    }

    #[test]
    fn all_types_and_comparison_operators_are_checked_without_conversion() {
        for (value, ty) in [
            (ExpressionValue::Bool(true), ExpressionType::Bool),
            (ExpressionValue::Int64(1), ExpressionType::Int64),
            (
                ExpressionValue::Float64(FiniteF64::new(1.0).unwrap()),
                ExpressionType::Float64,
            ),
            (ExpressionValue::String("x".into()), ExpressionType::String),
        ] {
            assert_eq!(
                check_expression_fields(&lit(value)).unwrap(),
                FieldCheck::Complete(ty)
            );
        }
        for operator in [
            ComparisonOperator::Eq,
            ComparisonOperator::Ne,
            ComparisonOperator::Lt,
            ComparisonOperator::Le,
            ComparisonOperator::Gt,
            ComparisonOperator::Ge,
        ] {
            let expression = Expression::Compare {
                operator,
                left: Box::new(lit(ExpressionValue::Int64(1))),
                right: Box::new(lit(ExpressionValue::Int64(2))),
            };
            assert_eq!(
                check_expression_fields(&expression).unwrap(),
                FieldCheck::Complete(ExpressionType::Bool)
            );
        }
        let mismatch = Expression::Compare {
            operator: ComparisonOperator::Eq,
            left: Box::new(lit(ExpressionValue::Int64(1))),
            right: Box::new(lit(ExpressionValue::Float64(FiniteF64::new(1.0).unwrap()))),
        };
        assert_eq!(
            check_expression_fields(&mismatch)
                .unwrap_err()
                .path
                .segments,
            vec![ExpressionPathSegment::Right]
        );
        let ordered_string = Expression::Compare {
            operator: ComparisonOperator::Lt,
            left: Box::new(lit(ExpressionValue::String("a".into()))),
            right: Box::new(lit(ExpressionValue::String("b".into()))),
        };
        assert_eq!(
            check_expression_fields(&ordered_string)
                .unwrap_err()
                .path
                .segments,
            vec![ExpressionPathSegment::Operator]
        );
    }

    #[test]
    fn field_check_defers_references_but_rejects_independent_errors() {
        let expression = Expression::Not(Box::new(reference()));
        assert_eq!(
            check_expression_fields(&expression).unwrap(),
            FieldCheck::PendingReferenceTypes
        );
        let bad = Expression::And(vec![reference(), lit(ExpressionValue::Int64(1))]);
        assert_eq!(
            check_expression_fields(&bad).unwrap_err().path.segments,
            vec![ExpressionPathSegment::OperandAt(1)]
        );
    }

    #[test]
    fn complete_check_reports_reference_and_root_errors() {
        let error = check_expression(&reference(), &Env(Err(ReferenceTypeError::FieldNotFound)))
            .unwrap_err();
        assert_eq!(
            error.path.segments,
            vec![ExpressionPathSegment::ReferenceFieldId]
        );
        assert_eq!(error.code, ExpressionErrorCode::ReferenceFieldNotFound);
        let error = check_expression(&reference(), &Env(Ok(ExpressionType::String))).unwrap_err();
        assert_eq!(error.code, ExpressionErrorCode::RootTypeMismatch);
        assert!(check_expression(&reference(), &Env(Ok(ExpressionType::Bool))).is_ok());
    }

    #[test]
    fn arity_string_depth_and_node_boundaries_are_enforced() {
        let invalid = Expression::And(vec![lit(ExpressionValue::Bool(true))]);
        assert_eq!(
            check_expression_fields(&invalid).unwrap_err().code,
            ExpressionErrorCode::InvalidArity
        );
        assert!(check_expression_fields(&lit(ExpressionValue::String("界".repeat(256)))).is_ok());
        assert_eq!(
            check_expression_fields(&lit(ExpressionValue::String("界".repeat(257))))
                .unwrap_err()
                .code,
            ExpressionErrorCode::InvalidLiteral
        );

        let mut depth64 = lit(ExpressionValue::Bool(true));
        for _ in 1..64 {
            depth64 = Expression::Not(Box::new(depth64));
        }
        assert!(check_expression_fields(&depth64).is_ok());
        assert_eq!(
            check_expression_fields(&Expression::Not(Box::new(depth64)))
                .unwrap_err()
                .code,
            ExpressionErrorCode::ExpressionTooDeep
        );

        let ok = Expression::And(
            (0..1023)
                .map(|_| lit(ExpressionValue::Bool(true)))
                .collect(),
        );
        assert_eq!(
            check_expression_fields(&ok).unwrap_err().code,
            ExpressionErrorCode::InvalidArity
        );
        // A broad valid tree reaches the node limit without violating depth or arity.
        let leaf = lit(ExpressionValue::Bool(true));
        let mut branches: Vec<_> = (0..63)
            .map(|_| Expression::And((0..15).map(|_| leaf.clone()).collect()))
            .collect();
        branches.push(Expression::And((0..14).map(|_| leaf.clone()).collect()));
        let at_limit = Expression::And(branches);
        assert!(check_expression_fields(&at_limit).is_ok());
        let over_limit = Expression::And(
            (0..64)
                .map(|_| Expression::And((0..16).map(|_| leaf.clone()).collect()))
                .collect(),
        );
        assert_eq!(
            check_expression_fields(&over_limit).unwrap_err().code,
            ExpressionErrorCode::ExpressionTooLarge
        );
    }

    #[test]
    fn traversal_reports_the_leftmost_depth_first_error() {
        let expression = Expression::And(vec![
            lit(ExpressionValue::Int64(1)),
            lit(ExpressionValue::String("x".repeat(257))),
        ]);
        let error = check_expression_fields(&expression).unwrap_err();
        assert_eq!(error.code, ExpressionErrorCode::InvalidOperandType);
        assert_eq!(
            error.path.segments,
            vec![ExpressionPathSegment::OperandAt(0)]
        );
    }
}
