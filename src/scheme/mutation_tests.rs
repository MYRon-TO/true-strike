use super::*;

    use crate::domain::id::{DecisionFieldId, OperatorId, SchemeId};
    use crate::scheme::model::{Expression, ExpressionValue, ParameterValue};
    use crate::scheme::registry::{
        OperatorConfigDescriptor, ParameterContract, ParameterSchema, StageOutputType,
    };

    struct Registry(Vec<OperatorConfigDescriptor>);
    impl OperatorConfigRegistry for Registry {
        fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
            self.0.iter().find(|item| &item.operator_id == id)
        }
    }

    fn sid(value: &str) -> StageId {
        StageId::new(value).unwrap()
    }
    fn oid(value: &str) -> OperatorId {
        OperatorId::new(value).unwrap()
    }
    fn registry() -> Registry {
        Registry(vec![OperatorConfigDescriptor {
            operator_id: oid("bool_op"),
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Bool,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("bool".into()),
            stage_output_fields: vec![],
            decision_fields: vec![],
        }])
    }
    fn stage(id: &str) -> StageConfig {
        StageConfig {
            stage_id: sid(id),
            operator_id: oid("bool_op"),
            enabled: true,
            parameters: ParameterValue::Bool(true),
        }
    }
    fn config() -> InspectionSchemeConfig {
        InspectionSchemeConfig {
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 7,
            name: "Name".into(),
            stages: vec![stage("a"), stage("b")],
            decision_rule: DecisionRule::AlwaysPass,
        }
    }
    fn code(error: AppCommandError) -> String {
        let AppCommandError::ConfigInvalid { code, .. } = error else {
            panic!()
        };
        code
    }

    #[test]
    fn all_variants_build_candidates_without_changing_identity() {
        let registry = registry();
        let original = config();
        let named =
            apply_draft_mutation(&original, DraftMutation::SetName("New".into()), &registry)
                .unwrap();
        assert_eq!(named.name, "New");
        let inserted = apply_draft_mutation(
            &original,
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("b")),
                stage: stage("c"),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(
            inserted
                .stages
                .iter()
                .map(|s| s.stage_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c", "b"]
        );
        let removed =
            apply_draft_mutation(&original, DraftMutation::RemoveStage(sid("a")), &registry)
                .unwrap();
        assert_eq!(removed.stages.len(), 1);
        let moved = apply_draft_mutation(
            &original,
            DraftMutation::MoveStage {
                stage_id: sid("a"),
                before_stage_id: None,
            },
            &registry,
        )
        .unwrap();
        assert_eq!(moved.stages[1].stage_id, sid("a"));
        let disabled = apply_draft_mutation(
            &original,
            DraftMutation::SetStageEnabled {
                stage_id: sid("a"),
                enabled: false,
            },
            &registry,
        )
        .unwrap();
        assert!(!disabled.stages[0].enabled);
        let defined = apply_draft_mutation(
            &original,
            DraftMutation::ReplaceStageDefinition {
                stage_id: sid("a"),
                operator_id: oid("bool_op"),
                parameters: ParameterValue::Bool(false),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(defined.stages[0].stage_id, sid("a"));
        let parameters = apply_draft_mutation(
            &original,
            DraftMutation::ReplaceStageParameters {
                stage_id: sid("a"),
                parameters: ParameterValue::Bool(false),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(parameters.stages[0].stage_id, sid("a"));
        let ruled = apply_draft_mutation(
            &original,
            DraftMutation::SetDecisionRule(DecisionRule::AlwaysFail),
            &registry,
        )
        .unwrap();
        assert_eq!(ruled.decision_rule, DecisionRule::AlwaysFail);
        for candidate in [
            named, inserted, removed, moved, disabled, defined, parameters, ruled,
        ] {
            assert_eq!(candidate.scheme_id, original.scheme_id);
            assert_eq!(candidate.revision, original.revision);
        }
        assert_eq!(original, config());
    }

    #[test]
    fn targets_anchors_duplicates_and_values_fail_structurally_and_leave_input_unchanged() {
        let registry = registry();
        let original = config();
        let cases = vec![
            DraftMutation::SetName(" bad".into()),
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("missing")),
                stage: stage("c"),
            },
            DraftMutation::InsertStage {
                before_stage_id: None,
                stage: stage("a"),
            },
            DraftMutation::RemoveStage(sid("missing")),
            DraftMutation::MoveStage {
                stage_id: sid("missing"),
                before_stage_id: None,
            },
            DraftMutation::MoveStage {
                stage_id: sid("a"),
                before_stage_id: Some(sid("a")),
            },
            DraftMutation::SetStageEnabled {
                stage_id: sid("missing"),
                enabled: false,
            },
            DraftMutation::ReplaceStageDefinition {
                stage_id: sid("missing"),
                operator_id: oid("bool_op"),
                parameters: ParameterValue::Bool(true),
            },
            DraftMutation::ReplaceStageParameters {
                stage_id: sid("missing"),
                parameters: ParameterValue::Bool(true),
            },
            DraftMutation::SetDecisionRule(DecisionRule::Expression(Expression::Not(Box::new(
                Expression::Literal(ExpressionValue::Int64(1)),
            )))),
        ];
        for mutation in cases {
            assert!(apply_draft_mutation(&original, mutation, &registry).is_err());
            assert_eq!(original, config());
        }
        assert_eq!(
            code(
                apply_draft_mutation(&original, DraftMutation::SetName(String::new()), &registry)
                    .unwrap_err()
            ),
            "name.empty"
        );
        assert_eq!(
            code(
                apply_draft_mutation(
                    &original,
                    DraftMutation::ReplaceStageParameters {
                        stage_id: sid("a"),
                        parameters: ParameterValue::Int64(1)
                    },
                    &registry
                )
                .unwrap_err()
            ),
            "operator.bool_op.parameter.invalid_type"
        );
    }

    #[test]
    fn insert_rejects_invalid_id_before_duplicate_without_changing_input() {
        let registry = registry();
        let mut original = config();
        let invalid_id = StageId::from_unchecked_lexeme("Bad Id");
        original.stages.push(StageConfig {
            stage_id: invalid_id.clone(),
            operator_id: oid("bool_op"),
            enabled: true,
            parameters: ParameterValue::Bool(true),
        });
        let error = apply_draft_mutation(
            &original,
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("b")),
                stage: StageConfig {
                    stage_id: invalid_id,
                    operator_id: oid("bool_op"),
                    enabled: true,
                    parameters: ParameterValue::Bool(true),
                },
            },
            &registry,
        )
        .unwrap_err();
        let AppCommandError::ConfigInvalid { location, code, .. } = error else {
            panic!("ConfigInvalid expected")
        };
        assert_eq!(code, "stage.invalid_id");
        assert_eq!(
            location,
            ConfigLocation::stage(1, StageLocation::StageId).unwrap()
        );
        assert_eq!(original.stages.len(), 3);
        assert_eq!(original.stages[2].stage_id.as_str(), "Bad Id");
    }

    #[test]
    fn reference_dependent_decision_rule_is_accepted_at_field_level() {
        let rule = DecisionRule::Expression(Expression::StageOutputRef {
            stage_id: sid("missing"),
            field_id: DecisionFieldId::new("result").unwrap(),
        });
        let candidate = apply_draft_mutation(
            &config(),
            DraftMutation::SetDecisionRule(rule.clone()),
            &registry(),
        )
        .unwrap();
        assert_eq!(candidate.decision_rule, rule);
        assert!(super::super::validation::validate_config(&candidate, &registry()).is_err());
    }
