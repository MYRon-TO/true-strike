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
                    value: "1".into(),
                }),
                right: Box::new(ExpressionNodeForm::Literal {
                    kind: LiteralKind::Int64,
                    value: "2".into(),
                }),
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
            value: "NaN".into(),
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

#[test]
fn selected_paths_use_bool_for_root_and_logic_nodes() {
    let no_references = |_: &str, _: &str| None;
    let cases = [
        ExpressionNodeForm::Not(Box::default()),
        ExpressionNodeForm::And(vec![
            ExpressionNodeForm::default(),
            ExpressionNodeForm::default(),
        ]),
        ExpressionNodeForm::Or(vec![
            ExpressionNodeForm::default(),
            ExpressionNodeForm::default(),
        ]),
    ];
    for expression in cases {
        assert_eq!(
            expression.candidate_type_constraint(&[], no_references),
            Ok(CandidateTypeConstraint::Exact(ExpressionType::Bool))
        );
        assert_eq!(
            expression.candidate_type_constraint(&[0], no_references),
            Ok(CandidateTypeConstraint::Exact(ExpressionType::Bool))
        );
    }
}

#[test]
fn equality_and_ordering_constraints_cover_all_operators_without_conversion() {
    let no_references = |_: &str, _: &str| None;
    for operator in [ComparisonOperator::Eq, ComparisonOperator::Ne] {
        for (kind, expected) in [
            (LiteralKind::Bool, ExpressionType::Bool),
            (LiteralKind::Int64, ExpressionType::Int64),
            (LiteralKind::Float64, ExpressionType::Float64),
            (LiteralKind::String, ExpressionType::String),
        ] {
            let expression = ExpressionNodeForm::Compare {
                operator,
                left: Box::default(),
                right: Box::new(ExpressionNodeForm::Literal {
                    kind,
                    value: "literal".into(),
                }),
            };
            assert_eq!(
                expression.candidate_type_constraint(&[0], no_references),
                Ok(CandidateTypeConstraint::Exact(expected))
            );
        }
    }

    for (kind, expected) in [
        (LiteralKind::Int64, ExpressionType::Int64),
        (LiteralKind::Float64, ExpressionType::Float64),
    ] {
        let expression = ExpressionNodeForm::Compare {
            operator: ComparisonOperator::Lt,
            left: Box::default(),
            right: Box::new(ExpressionNodeForm::Literal {
                kind,
                value: "numeric".into(),
            }),
        };
        assert_eq!(
            expression.candidate_type_constraint(&[0], no_references),
            Ok(CandidateTypeConstraint::Exact(expected))
        );
    }
    for operator in [
        ComparisonOperator::Lt,
        ComparisonOperator::Le,
        ComparisonOperator::Gt,
        ComparisonOperator::Ge,
    ] {
        let expression = ExpressionNodeForm::Compare {
            operator,
            left: Box::default(),
            right: Box::new(ExpressionNodeForm::StageOutputRef {
                stage_id: "unknown".into(),
                field_id: "field".into(),
            }),
        };
        assert_eq!(
            expression.candidate_type_constraint(&[0], no_references),
            Ok(CandidateTypeConstraint::Numeric)
        );
    }
    assert!(CandidateTypeConstraint::Numeric.accepts(ExpressionType::Int64));
    assert!(CandidateTypeConstraint::Numeric.accepts(ExpressionType::Float64));
    assert!(!CandidateTypeConstraint::Numeric.accepts(ExpressionType::Bool));
    assert!(
        !CandidateTypeConstraint::Exact(ExpressionType::Int64).accepts(ExpressionType::Float64)
    );
}

#[test]
fn local_reference_resolution_distinguishes_valid_invalid_and_unknown_types() {
    let reference = ExpressionNodeForm::StageOutputRef {
        stage_id: "stage".into(),
        field_id: "field".into(),
    };
    let expression = ExpressionNodeForm::Compare {
        operator: ComparisonOperator::Eq,
        left: Box::new(reference.clone()),
        right: Box::new(ExpressionNodeForm::Literal {
            kind: LiteralKind::Bool,
            value: "true".into(),
        }),
    };
    assert_eq!(
        expression.candidate_type_constraint(&[0], |stage, field| {
            (stage == "stage" && field == "field").then_some(ExpressionType::Bool)
        }),
        Ok(CandidateTypeConstraint::Exact(ExpressionType::Bool))
    );
    let unknown = ExpressionNodeForm::Compare {
        operator: ComparisonOperator::Eq,
        left: Box::new(reference),
        right: Box::default(),
    };
    assert_eq!(
        unknown.candidate_type_constraint(&[1], |_, _| None),
        Ok(CandidateTypeConstraint::Any)
    );
}
