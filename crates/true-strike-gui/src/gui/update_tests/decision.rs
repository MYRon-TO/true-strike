use super::*;
use crate::domain::id::DecisionFieldId;
use edit_channels::{cleanup, fixture};
use expression::StageOutputRefForm;
use layout::{Message as L, Panel::Decision};

fn rule(shell: &Shell) -> &DecisionRuleForm {
    &shell.edit_form.as_ref().unwrap().decision_rule
}

#[tokio::test]
async fn local_tree_and_selection_survive_maximize_restore_and_stage_commit() {
    let (mut shell, sender) = fixture();
    for message in [
        Message::Channel(channels::Action::Select(main_channel())),
        Message::Layout(L::OpenBase(Decision)),
        Message::SetDecisionRule(DecisionRuleForm::Expression(ExpressionNodeForm::default())),
        Message::ReplaceExpressionNode(ExpressionNodeKind::And),
        Message::AddExpressionOperand(vec![]),
        Message::RemoveExpressionOperand {
            parent: vec![],
            index: 0,
        },
        Message::SelectExpressionNode(vec![1]),
        Message::ReplaceExpressionNode(ExpressionNodeKind::Compare),
        Message::SetComparisonOperator(crate::scheme::ComparisonOperator::Gt),
        Message::SelectExpressionNode(vec![1, 1]),
        Message::SetLiteralKind(expression::LiteralKind::Float64),
        Message::EditExpressionValue("0.".into()),
    ] {
        let _ = update(&mut shell, message);
    }
    let local = DecisionRuleForm::Expression(ExpressionNodeForm::And(vec![
        ExpressionNodeForm::default(),
        ExpressionNodeForm::Compare {
            operator: crate::scheme::ComparisonOperator::Gt,
            left: Box::default(),
            right: Box::new(ExpressionNodeForm::Literal {
                kind: expression::LiteralKind::Float64,
                value: "0.".into(),
            }),
        },
    ]));
    let before = shell.workspace.layout.clone();
    let _ = update(&mut shell, Message::Layout(L::Maximize(Decision)));
    assert_ne!(shell.workspace.layout, before);
    assert_eq!(rule(&shell), &local);
    let _ = update(&mut shell, Message::Layout(L::Restore));
    assert_eq!(shell.workspace.layout, before);
    let _ = update(&mut shell, Message::EditStageDisplayName("renamed".into()));
    assert_eq!(
        update(&mut shell, Message::SubmitStageDisplayName).units(),
        1
    );
    sender.send_modify(|snapshot| {
        let Screen::Edit(screen) = &mut snapshot.screen else {
            unreachable!()
        };
        screen.draft.channels[0].stages[0].display_name = "renamed".into();
        screen.draft.draft_version += 1;
    });
    let _ = update(&mut shell, Message::Refresh);
    let _ = update(
        &mut shell,
        Message::Modified(ModifyDraftResponse::DraftModified(5)),
    );
    assert_eq!(rule(&shell), &local);
    assert_eq!(shell.selected_expression_path, [1, 1]);
    assert_eq!(workspace::dirty(&shell), [workspace::Unit::Decision]);
    cleanup(shell).await;
}

#[tokio::test]
async fn same_named_stages_keep_identity_until_explicit_reference_repair() {
    let (mut shell, sender) = fixture();
    shell.started.as_mut().unwrap()._editor_catalog = Arc::new(
        OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::formal(
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        )),
    );
    let right = StageId::new("right").unwrap();
    let left = StageId::new("shape").unwrap();
    let field = DecisionFieldId::new("matched").unwrap();
    sender.send_modify(|snapshot| {
        let Screen::Edit(screen) = &mut snapshot.screen else {
            unreachable!()
        };
        screen.draft.channels[0].stages[0].enabled = true;
        let mut stage = screen.draft.channels[0].stages[0].clone();
        stage.stage_id = right.clone();
        screen.draft.channels[1].stages.push(stage.clone());
        stage.stage_id = StageId::new("right_second").unwrap();
        screen.draft.channels[1].stages.push(stage);
        screen.draft.draft_version += 1;
    });
    let expected = |stage_id| {
        DecisionRuleForm::Expression(ExpressionNodeForm::StageOutputRef {
            reference: StageOutputRefForm {
                pending_channel_id: None,
                stage_id: Some(stage_id),
                field_id: Some(field.clone()),
            },
        })
    };
    for message in [
        Message::Refresh,
        Message::SetDecisionRule(DecisionRuleForm::Expression(ExpressionNodeForm::default())),
        Message::ReplaceExpressionNode(ExpressionNodeKind::StageOutputRef),
        Message::SelectExpressionStage(right.clone()),
    ] {
        let _ = update(&mut shell, message);
    }
    let incomplete = |pending_channel_id| {
        DecisionRuleForm::Expression(ExpressionNodeForm::StageOutputRef {
            reference: StageOutputRefForm {
                pending_channel_id,
                ..Default::default()
            },
        })
    };
    assert_eq!(rule(&shell), &incomplete(None));
    let _ = update(&mut shell, Message::SelectExpressionChannel(main_channel()));
    assert_eq!(rule(&shell), &expected(left.clone()));
    let other = ChannelId::new("other").unwrap();
    let _ = update(&mut shell, Message::SelectExpressionChannel(other.clone()));
    let _ = update(&mut shell, Message::SelectExpressionStage(left.clone()));
    assert_eq!(rule(&shell), &incomplete(Some(other)));
    assert!(rule(&shell).build().is_err());
    let _ = update(&mut shell, Message::SelectExpressionStage(right.clone()));
    assert_eq!(rule(&shell), &expected(right.clone()));
    for delete in [false, true] {
        sender.send_modify(|snapshot| {
            let Screen::Edit(screen) = &mut snapshot.screen else {
                unreachable!()
            };
            if delete {
                screen.draft.channels[0].stages.clear();
            } else {
                screen.draft.channels.reverse();
            }
            screen.draft.draft_version += 1;
        });
        let _ = update(&mut shell, Message::Refresh);
        assert_eq!(rule(&shell), &expected(right.clone()));
        let runtime = shell.started.as_ref().unwrap();
        let Screen::Edit(screen) = &runtime.snapshot.screen else {
            unreachable!()
        };
        let DecisionRuleForm::Expression(root) = rule(&shell) else {
            unreachable!()
        };
        assert_eq!(
            reference_candidates::has_invalid_reference(
                &screen.draft,
                &runtime._editor_catalog,
                root
            ),
            delete
        );
    }
    let _ = update(&mut shell, Message::SelectExpressionChannel(main_channel()));
    assert_eq!(rule(&shell), &expected(left));
    assert_eq!(update(&mut shell, Message::SubmitDecisionRule).units(), 1);
    cleanup(shell).await;
}

#[tokio::test]
async fn unique_reference_defaults_are_submittable_and_round_trip() {
    let (mut shell, sender) = fixture();
    shell.started.as_mut().unwrap()._editor_catalog = Arc::new(
        OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::formal(
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        )),
    );
    sender.send_modify(|snapshot| {
        let Screen::Edit(screen) = &mut snapshot.screen else {
            unreachable!()
        };
        screen.draft.channels[0].stages[0].enabled = true;
        screen.draft.draft_version += 1;
    });
    for message in [
        Message::Refresh,
        Message::SetDecisionRule(DecisionRuleForm::Expression(ExpressionNodeForm::default())),
        Message::ReplaceExpressionNode(ExpressionNodeKind::StageOutputRef),
    ] {
        let _ = update(&mut shell, message);
    }
    let built = rule(&shell).build().unwrap();
    assert_eq!(rule(&shell), &DecisionRuleForm::from_rule(&built));
    assert_eq!(update(&mut shell, Message::SubmitDecisionRule).units(), 1);
    cleanup(shell).await;
}
