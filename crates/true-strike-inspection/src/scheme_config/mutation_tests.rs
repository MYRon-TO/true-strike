use super::*;

use crate::config::model::{Expression, ExpressionValue, ParameterValue};
use crate::descriptor::{
    DecisionFieldDescriptor, OperatorConfigDescriptor, ParameterContract, ParameterField,
    ParameterSchema, StageOutputFieldDescriptor, StageOutputType,
};
use crate::domain::id::{
    DecisionFieldId, OperatorId, ParameterFieldId, SchemeId, StageOutputFieldId,
};

struct Registry(Vec<OperatorConfigDescriptor>);
impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.0.iter().find(|item| &item.operator_id == id)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(self.0.iter())
    }
}

fn sid(value: &str) -> StageId {
    StageId::new(value).unwrap()
}
fn oid(value: &str) -> OperatorId {
    OperatorId::new(value).unwrap()
}
fn registry() -> Registry {
    Registry(vec![
        OperatorConfigDescriptor {
            operator_id: oid("bool_op"),
            editor_display_name: "Bool".into(),
            editor_capability: None,
            authoring_capability: None,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Bool,
                schema_error_mapper: None,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("bool".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
            decision_fields: vec![DecisionFieldDescriptor {
                field_id: DecisionFieldId::new("result").unwrap(),
                output_field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
        },
        OperatorConfigDescriptor {
            operator_id: oid("ref_op"),
            editor_display_name: "Reference".into(),
            editor_capability: None,
            authoring_capability: None,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object {
                    fields: vec![ParameterField {
                        field_id: ParameterFieldId::new("input").unwrap(),
                        required: true,
                        schema: ParameterSchema::StageOutputReference {
                            expected_stage_output_type: StageOutputType("bool".into()),
                            expected_field_type: ExpressionType::Bool,
                        },
                    }],
                },
                schema_error_mapper: None,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("bool".into()),
            stage_output_fields: vec![],
            decision_fields: vec![],
        },
    ])
}
fn stage(id: &str) -> StageConfig {
    StageConfig {
        stage_id: sid(id),
        display_name: format!("Stage {id}"),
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
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![stage("a"), stage("b")],
        }],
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
        apply_draft_mutation(&original, DraftMutation::SetName("New".into()), &registry).unwrap();
    assert_eq!(named.name, "New");
    let inserted = apply_draft_mutation(
        &original,
        DraftMutation::InsertStage {
            channel_id: ChannelId::new("main").unwrap(),
            before_stage_id: Some(sid("b")),
            stage: stage("c"),
        },
        &registry,
    )
    .unwrap();
    assert_eq!(
        inserted.channels[0]
            .stages
            .iter()
            .map(|s| s.stage_id.as_str())
            .collect::<Vec<_>>(),
        ["a", "c", "b"]
    );
    let removed =
        apply_draft_mutation(&original, DraftMutation::RemoveStage(sid("a")), &registry).unwrap();
    assert_eq!(removed.channels[0].stages.len(), 1);
    let moved = apply_draft_mutation(
        &original,
        DraftMutation::MoveStage {
            stage_id: sid("a"),
            before_stage_id: None,
        },
        &registry,
    )
    .unwrap();
    assert_eq!(moved.channels[0].stages[1].stage_id, sid("a"));
    let disabled = apply_draft_mutation(
        &original,
        DraftMutation::SetStageEnabled {
            stage_id: sid("a"),
            enabled: false,
        },
        &registry,
    )
    .unwrap();
    assert!(!disabled.channels[0].stages[0].enabled);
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
    assert_eq!(defined.channels[0].stages[0].stage_id, sid("a"));
    let parameters = apply_draft_mutation(
        &original,
        DraftMutation::ReplaceStageParameters {
            stage_id: sid("a"),
            parameters: ParameterValue::Bool(false),
        },
        &registry,
    )
    .unwrap();
    assert_eq!(parameters.channels[0].stages[0].stage_id, sid("a"));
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
fn six_stage_mutations_each_produce_exactly_one_atomic_candidate() {
    let registry = registry();
    let original = config();
    let mut cases = Vec::new();

    let mut inserted = original.clone();
    inserted.channels[0].stages.insert(1, stage("c"));
    cases.push((
        "insert",
        DraftMutation::InsertStage {
            channel_id: ChannelId::new("main").unwrap(),
            before_stage_id: Some(sid("b")),
            stage: stage("c"),
        },
        inserted,
    ));

    let mut removed = original.clone();
    removed.channels[0].stages.remove(0);
    cases.push(("remove", DraftMutation::RemoveStage(sid("a")), removed));

    let mut moved = original.clone();
    let first = moved.channels[0].stages.remove(0);
    moved.channels[0].stages.push(first);
    cases.push((
        "move",
        DraftMutation::MoveStage {
            stage_id: sid("a"),
            before_stage_id: None,
        },
        moved,
    ));

    let mut disabled = original.clone();
    disabled.channels[0].stages[0].enabled = false;
    cases.push((
        "enable",
        DraftMutation::SetStageEnabled {
            stage_id: sid("a"),
            enabled: false,
        },
        disabled,
    ));

    let mut replaced = original.clone();
    replaced.channels[0].stages[0].parameters = ParameterValue::Bool(false);
    cases.push((
        "replace parameters",
        DraftMutation::ReplaceStageParameters {
            stage_id: sid("a"),
            parameters: ParameterValue::Bool(false),
        },
        replaced,
    ));

    let mut renamed = original.clone();
    renamed.channels[0].stages[0].display_name = "Renamed".into();
    cases.push((
        "rename",
        DraftMutation::SetStageDisplayName {
            stage_id: sid("a"),
            display_name: "Renamed".into(),
        },
        renamed,
    ));

    for (case, mutation, expected) in cases {
        let actual = apply_draft_mutation(&original, mutation, &registry)
            .unwrap_or_else(|error| panic!("{case} failed: {error:?}"));
        assert_eq!(actual, expected, "{case} changed more than its target");
        assert_eq!(original, config(), "{case} mutated its input");
    }
}

#[test]
fn six_stage_mutation_failures_leave_the_complete_input_unchanged() {
    let registry = registry();
    let original = config();
    let cases = vec![
        DraftMutation::SetName(" bad".into()),
        DraftMutation::InsertStage {
            channel_id: ChannelId::new("main").unwrap(),
            before_stage_id: Some(sid("missing")),
            stage: stage("c"),
        },
        DraftMutation::InsertStage {
            channel_id: ChannelId::new("main").unwrap(),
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
    original.channels[0].stages.push(StageConfig {
        stage_id: invalid_id.clone(),
        display_name: "Invalid stage".into(),
        operator_id: oid("bool_op"),
        enabled: true,
        parameters: ParameterValue::Bool(true),
    });
    let error = apply_draft_mutation(
        &original,
        DraftMutation::InsertStage {
            channel_id: ChannelId::new("main").unwrap(),
            before_stage_id: Some(sid("b")),
            stage: StageConfig {
                stage_id: invalid_id,
                display_name: "Invalid stage".into(),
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
        ConfigLocation::stage(0, 1, StageLocation::StageId).unwrap()
    );
    assert_eq!(original.channels[0].stages.len(), 3);
    assert_eq!(original.channels[0].stages[2].stage_id.as_str(), "Bad Id");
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

#[test]
fn set_stage_display_name_validates_after_lookup_and_only_changes_the_name() {
    let registry = registry();
    let mut original = config();
    original.decision_rule = DecisionRule::Expression(Expression::StageOutputRef {
        stage_id: sid("a"),
        field_id: DecisionFieldId::new("result").unwrap(),
    });
    original.channels[0].stages[1].operator_id = oid("ref_op");
    original.channels[0].stages[1].parameters = ParameterValue::Object(vec![(
        "input".into(),
        ParameterValue::Object(vec![
            ("stage_id".into(), ParameterValue::String("a".into())),
            ("field_id".into(), ParameterValue::String("matched".into())),
        ]),
    )]);
    let before = original.clone();
    assert!(super::super::validation::validate_config(&original, &registry).is_ok());

    let renamed = apply_draft_mutation(
        &original,
        DraftMutation::SetStageDisplayName {
            stage_id: sid("a"),
            display_name: original.channels[0].stages[1].display_name.clone(),
        },
        &registry,
    )
    .unwrap();
    assert_eq!(renamed.channels[0].stages[0].display_name, "Stage b");
    assert_eq!(
        renamed.channels[0].stages[0].stage_id,
        before.channels[0].stages[0].stage_id
    );
    assert_eq!(
        renamed.channels[0].stages[0].operator_id,
        before.channels[0].stages[0].operator_id
    );
    assert_eq!(
        renamed.channels[0].stages[0].enabled,
        before.channels[0].stages[0].enabled
    );
    assert_eq!(
        renamed.channels[0].stages[0].parameters,
        before.channels[0].stages[0].parameters
    );
    assert_eq!(
        renamed.channels[0].stages[1].parameters,
        before.channels[0].stages[1].parameters
    );
    assert_eq!(renamed.channels[0].stages[1], before.channels[0].stages[1]);
    assert_eq!(renamed.decision_rule, before.decision_rule);
    assert_eq!(original, before);

    for (display_name, expected_code) in [
        (String::new(), "stage.display_name.empty"),
        ("x".repeat(129), "stage.display_name.too_long"),
        ("bad\nname".into(), "stage.display_name.invalid_character"),
    ] {
        let error = apply_draft_mutation(
            &original,
            DraftMutation::SetStageDisplayName {
                stage_id: sid("a"),
                display_name,
            },
            &registry,
        )
        .unwrap_err();
        let AppCommandError::ConfigInvalid { location, code, .. } = error else {
            panic!("ConfigInvalid expected")
        };
        assert_eq!(code, expected_code);
        assert_eq!(
            location,
            ConfigLocation::stage(0, 0, StageLocation::DisplayName).unwrap()
        );
        assert_eq!(original, before);
    }

    let error = apply_draft_mutation(
        &original,
        DraftMutation::SetStageDisplayName {
            stage_id: sid("missing"),
            display_name: String::new(),
        },
        &registry,
    )
    .unwrap_err();
    let AppCommandError::ConfigInvalid { location, code, .. } = error else {
        panic!("ConfigInvalid expected")
    };
    assert_eq!(code, "stage.not_found");
    assert_eq!(location, ConfigLocation::Channels);
}

#[test]
fn other_stage_mutations_preserve_display_names() {
    let registry = registry();
    let original = config();
    let mutations = [
        DraftMutation::SetStageEnabled {
            stage_id: sid("a"),
            enabled: false,
        },
        DraftMutation::ReplaceStageDefinition {
            stage_id: sid("a"),
            operator_id: oid("bool_op"),
            parameters: ParameterValue::Bool(false),
        },
        DraftMutation::ReplaceStageParameters {
            stage_id: sid("a"),
            parameters: ParameterValue::Bool(false),
        },
        DraftMutation::MoveStage {
            stage_id: sid("a"),
            before_stage_id: None,
        },
    ];
    for mutation in mutations {
        let candidate = apply_draft_mutation(&original, mutation, &registry).unwrap();
        for stage in &candidate.channels[0].stages {
            let prior = original.channels[0]
                .stages
                .iter()
                .find(|item| item.stage_id == stage.stage_id)
                .unwrap();
            assert_eq!(stage.display_name, prior.display_name);
        }
    }
}

#[test]
fn channel_edits_preserve_identity_and_keep_stage_anchors_local() {
    let registry = registry();
    let main = ChannelId::new("main").unwrap();
    let right = ChannelId::new("right").unwrap();
    let mut draft = config();
    for mutation in [
        DraftMutation::InsertChannel {
            channel_id: right.clone(),
            display_name: "Main".into(),
            before_channel_id: Some(main.clone()),
        },
        DraftMutation::InsertStage {
            channel_id: right.clone(),
            before_stage_id: None,
            stage: stage("c"),
        },
        DraftMutation::SetChannelDisplayName {
            channel_id: right.clone(),
            display_name: " Right ".into(),
        },
        DraftMutation::MoveChannel {
            channel_id: right.clone(),
            before_channel_id: None,
        },
    ] {
        draft = apply_draft_mutation(&draft, mutation, &registry).unwrap();
    }
    assert_eq!(draft.channels[0], config().channels[0]);
    assert_eq!(
        draft.channels[1],
        ChannelConfig {
            channel_id: right.clone(),
            display_name: " Right ".into(),
            stages: vec![stage("c")]
        }
    );
    for mutation in [
        DraftMutation::MoveStage {
            stage_id: sid("c"),
            before_stage_id: Some(sid("a")),
        },
        DraftMutation::InsertStage {
            channel_id: right.clone(),
            before_stage_id: Some(sid("a")),
            stage: stage("d"),
        },
    ] {
        assert!(
            matches!(apply_draft_mutation(&draft,mutation,&registry),Err(AppCommandError::ConfigInvalid{location:ConfigLocation::Channel{index:1,field:ChannelLocation::Stages},code,..}) if code=="stage.anchor_not_found")
        );
    }
    assert_eq!(
        code(
            apply_draft_mutation(
                &draft,
                DraftMutation::InsertStage {
                    channel_id: right,
                    before_stage_id: None,
                    stage: stage("a")
                },
                &registry
            )
            .unwrap_err()
        ),
        "stage.duplicate_id"
    );
}

#[test]
fn removing_last_channel_allows_editing_but_prevents_saving() {
    let registry = registry();
    let main = ChannelId::new("main").unwrap();
    let empty = apply_draft_mutation(
        &config(),
        DraftMutation::RemoveChannel(main.clone()),
        &registry,
    )
    .unwrap();
    assert!(empty.channels.is_empty());
    assert_eq!(
        code(crate::config::encode(&empty, &registry).unwrap_err()),
        "channels.empty"
    );
    let restored = apply_draft_mutation(
        &empty,
        DraftMutation::InsertChannel {
            channel_id: main,
            display_name: "Main".into(),
            before_channel_id: None,
        },
        &registry,
    )
    .unwrap();
    assert!(restored.channels[0].stages.is_empty());
    crate::config::encode(&restored, &registry).unwrap();
}
