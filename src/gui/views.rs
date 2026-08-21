use super::*;

use super::texts::{
    camera_status_text, command_status_text, inspection_status_text, presentation_outcome_text,
};
use iced::widget::{column, row};
pub(super) fn view(shell: &Shell) -> Element<'_, Message> {
    if shell.shutdown == GuiShutdownState::Waiting {
        return container(column![text("True Strike"), text("Shutting down…")].spacing(12))
            .padding(24)
            .into();
    }

    let Some(runtime) = shell.started.as_ref() else {
        return container(column![text("True Strike"), text("Starting…")].spacing(12))
            .padding(24)
            .into();
    };

    let status = column![
        text(format!(
            "Camera: {}",
            camera_status_text(runtime.snapshot.camera_status)
        )),
        text(format!(
            "Inspection: {}",
            inspection_status_text(&runtime.snapshot.inspection_status)
        )),
        text(format!(
            "Command: {}",
            command_status_text(runtime.snapshot.command_status)
        )),
    ]
    .spacing(4);

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => column![text("Starting…")],
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => edit_view(shell, screen),
        Screen::Production(screen) => column![
            text("Production").size(28),
            text(format!("Scheme: {}", screen.scheme_id.as_str())),
            text(format!("Revision: {}", screen.scheme_revision)),
            text(format!("Name: {}", screen.scheme_name)),
            preview_view(shell.preview.as_ref()),
            button("Start Production Inspection")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::StartInspection)),
            button("Return Home")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::ReturnHome)),
            presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
        ]
        .spacing(10),
    };

    let mut content = column![status, body, button("Exit").on_press(Message::Exit)].spacing(16);
    if let Some(notice) = &shell.notice {
        content = content.push(text(notice));
    }
    container(scrollable(content))
        .padding(24)
        .width(Length::Fill)
        .into()
}

fn home_view(shell: &Shell) -> iced::widget::Column<'_, Message> {
    let candidate = shell.candidate_path.as_ref().map_or_else(
        || "No scheme selected".into(),
        |path| path.display().to_string(),
    );
    column![
        text("Home").size(28),
        text(candidate),
        row![
            button("Choose scheme")
                .on_press_maybe((!shell.dialog_open).then_some(Message::ChooseFile)),
            button("Enter Edit").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterEdit)
            ),
            button("Enter Production").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterProduction)
            ),
        ]
        .spacing(8),
    ]
    .spacing(10)
}

fn edit_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Column<'a, Message> {
    let locked = shell.command_in_flight || shell.modify_observation.is_some();
    let Some(form) = shell.edit_form.as_ref() else {
        return column![text("Edit"), text("Waiting for complete draft snapshot…")];
    };
    let mut stages = column![text("Stages").size(22)].spacing(8);
    for (index, stage) in form.stages.iter().enumerate() {
        let mut stage_view = column![
            text(format!(
                "{} — color_mean_match — {}",
                stage.stage_id.as_str(),
                if stage.enabled { "enabled" } else { "disabled" }
            )),
            row![
                button("Up")
                    .on_press_maybe((!locked && index > 0).then_some(Message::MoveStageUp(index))),
                button("Down").on_press_maybe(
                    (!locked && index + 1 < form.stages.len())
                        .then_some(Message::MoveStageDown(index))
                ),
                button(if stage.enabled { "Disable" } else { "Enable" })
                    .on_press_maybe((!locked).then_some(Message::ToggleStage(index))),
                button("Remove").on_press_maybe((!locked).then_some(Message::RemoveStage(index))),
            ]
            .spacing(6),
        ]
        .spacing(5);
        if let Some(parameters) = &stage.parameters {
            stage_view = stage_view.push(color_form_view(
                parameters,
                move |field, value| Message::EditStageField(index, field, value),
                locked,
            ));
            stage_view = stage_view.push(
                row![
                    button("Replace parameters")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageParameters(index))),
                    button("Replace definition")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageDefinition(index))),
                ]
                .spacing(6),
            );
        }
        stages = stages.push(container(stage_view).padding(8));
    }

    let name_input = disableable_input("Scheme name", &form.name, Message::EditName, locked);
    let decision = decision_rule_view(&form.decision_rule, &shell.selected_expression_path, locked);
    column![
        text("Edit").size(28),
        text(format!("Path: {}", screen.config_path.display())),
        text(format!("Scheme: {}", screen.draft.scheme_id.as_str())),
        text(format!("Revision: {}", screen.draft.revision)),
        text(format!("Draft version: {}", screen.draft.draft_version)),
        row![
            name_input,
            button("Modify name").on_press_maybe((!locked).then_some(Message::SubmitName))
        ]
        .spacing(6),
        stages,
        text("Insert color_mean_match").size(22),
        color_form_view(&shell.insert_form, Message::EditInsertField, locked),
        button("Insert stage at end").on_press_maybe((!locked).then_some(Message::InsertStage)),
        decision,
        row![
            button("Validate Draft").on_press_maybe((!locked).then_some(Message::ValidateDraft)),
            button("Start Test Inspection")
                .on_press_maybe((!locked).then_some(Message::StartTestInspection)),
            button("Save Draft").on_press_maybe((!locked).then_some(Message::SaveDraft)),
            button("Return Home").on_press_maybe((!locked).then_some(Message::ReturnHome)),
        ]
        .spacing(8),
        preview_view(shell.preview.as_ref()),
        presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
    ]
    .spacing(10)
}

fn disableable_input<'a, F>(
    placeholder: &'a str,
    value: &'a str,
    on_input: F,
    disabled: bool,
) -> iced::widget::TextInput<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    let input = text_input(placeholder, value);
    if disabled {
        input
    } else {
        input.on_input(on_input)
    }
}

fn color_form_view<'a, F>(
    form: &'a ColorMeanMatchForm,
    message: F,
    disabled: bool,
) -> iced::widget::Column<'a, Message>
where
    F: Fn(ColorField, String) -> Message + Copy + 'a,
{
    let field = |label: &'a str, value: &'a str, kind| {
        let input = text_input(label, value);
        if disabled {
            input
        } else {
            input.on_input(move |value| message(kind, value))
        }
    };
    column![
        row![
            field("roi.x", &form.roi_x, ColorField::RoiX),
            field("roi.y", &form.roi_y, ColorField::RoiY)
        ]
        .spacing(4),
        row![
            field("roi.width", &form.roi_width, ColorField::RoiWidth),
            field("roi.height", &form.roi_height, ColorField::RoiHeight)
        ]
        .spacing(4),
        row![
            field("target.h_deg", &form.target_h_deg, ColorField::TargetHDeg),
            field("target.s", &form.target_s, ColorField::TargetS),
            field("target.v", &form.target_v, ColorField::TargetV)
        ]
        .spacing(4),
        row![
            field(
                "tolerance.h_deg",
                &form.tolerance_h_deg,
                ColorField::ToleranceHDeg
            ),
            field("tolerance.s", &form.tolerance_s, ColorField::ToleranceS),
            field("tolerance.v", &form.tolerance_v, ColorField::ToleranceV)
        ]
        .spacing(4),
    ]
    .spacing(4)
}

fn decision_rule_view<'a>(
    rule: &'a DecisionRuleForm,
    selected_path: &'a [usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        text("Decision rule").size(22),
        row![
            button("AlwaysPass").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysPass)),
            ),
            button("AlwaysFail").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysFail)),
            ),
            button("Expression").on_press_maybe((!locked).then(|| {
                Message::SetDecisionRule(
                    DecisionRuleForm::Expression(ExpressionNodeForm::default()),
                )
            })),
        ]
        .spacing(4),
    ]
    .spacing(6);

    match rule {
        DecisionRuleForm::AlwaysPass => view = view.push(text("AlwaysPass")),
        DecisionRuleForm::AlwaysFail => view = view.push(text("AlwaysFail")),
        DecisionRuleForm::Expression(root) => {
            view = view
                .push(text("Structured prefix tree"))
                .push(expression_tree_view(
                    root,
                    Vec::new(),
                    selected_path,
                    locked,
                ))
                .push(selected_node_editor(root, selected_path, locked))
                .push(
                    button("Modify decision rule")
                        .on_press_maybe((!locked).then_some(Message::SubmitDecisionRule)),
                );
        }
    }
    view
}

fn expression_tree_view<'a>(
    node: &'a ExpressionNodeForm,
    path: Vec<usize>,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let marker = if path == selected_path { ">" } else { " " };
    let mut view =
        column![
            row![
        text(format!("{}{} {}", "  ".repeat(path.len()), marker, node.summary())),
        button("Select").on_press_maybe(
            (!locked).then(|| Message::SelectExpressionNode(path.clone())),
        ),
    ]
            .spacing(4)
        ]
        .spacing(3);

    match node {
        ExpressionNodeForm::Not(operand) => {
            let mut child = path;
            child.push(0);
            view = view.push(expression_tree_view(operand, child, selected_path, locked));
        }
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            view = view.push(
                button("Add operand").on_press_maybe(
                    (!locked && operands.len() < 64)
                        .then(|| Message::AddExpressionOperand(path.clone())),
                ),
            );
            for (index, operand) in operands.iter().enumerate() {
                let mut child = path.clone();
                child.push(index);
                view = view.push(
                    row![
                        expression_tree_view(operand, child, selected_path, locked),
                        button("Remove").on_press_maybe((!locked && operands.len() > 2).then(
                            || {
                                Message::RemoveExpressionOperand {
                                    parent: path.clone(),
                                    index,
                                }
                            }
                        ),),
                    ]
                    .spacing(4),
                );
            }
        }
        ExpressionNodeForm::Compare { left, right, .. } => {
            let mut left_path = path.clone();
            left_path.push(0);
            let mut right_path = path;
            right_path.push(1);
            view = view
                .push(text("left"))
                .push(expression_tree_view(left, left_path, selected_path, locked))
                .push(text("right"))
                .push(expression_tree_view(
                    right,
                    right_path,
                    selected_path,
                    locked,
                ));
        }
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. } => {}
    }
    view
}

fn selected_node_editor<'a>(
    root: &'a ExpressionNodeForm,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let Some(node) = root.node(selected_path) else {
        return column![text("Selected node is no longer present")];
    };
    let kinds = row![
        node_kind_button("Literal", ExpressionNodeKind::Literal, locked),
        node_kind_button("StageOutputRef", ExpressionNodeKind::StageOutputRef, locked),
        node_kind_button("Not", ExpressionNodeKind::Not, locked),
        node_kind_button("And", ExpressionNodeKind::And, locked),
        node_kind_button("Or", ExpressionNodeKind::Or, locked),
        node_kind_button("Compare", ExpressionNodeKind::Compare, locked),
    ]
    .spacing(4);
    let editor: Element<'a, Message> = match node {
        ExpressionNodeForm::Literal { value, .. } => column![
            row![
                button("Bool").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Bool))
                ),
                button("Int64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Int64))
                ),
                button("Float64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Float64))
                ),
                button("String").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::String))
                ),
            ]
            .spacing(4),
            disableable_input("Literal value", value, Message::EditExpressionValue, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::StageOutputRef { stage_id, field_id } => row![
            disableable_input("stage_id", stage_id, Message::EditExpressionStageId, locked),
            disableable_input("field_id", field_id, Message::EditExpressionFieldId, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Compare { operator, .. } => column![
            text(format!("Operator: {operator:?}")),
            row![
                comparison_button("Eq", crate::scheme::ComparisonOperator::Eq, locked),
                comparison_button("Ne", crate::scheme::ComparisonOperator::Ne, locked),
                comparison_button("Lt", crate::scheme::ComparisonOperator::Lt, locked),
                comparison_button("Le", crate::scheme::ComparisonOperator::Le, locked),
                comparison_button("Gt", crate::scheme::ComparisonOperator::Gt, locked),
                comparison_button("Ge", crate::scheme::ComparisonOperator::Ge, locked),
            ]
            .spacing(4),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Not(_) => text("Not has one editable child node.").into(),
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            text(format!("{} ordered operands", operands.len())).into()
        }
    };
    column![text("Selected node editor"), kinds, editor].spacing(5)
}

fn node_kind_button<'a>(
    label: &'a str,
    kind: ExpressionNodeKind,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::ReplaceExpressionNode(kind)))
}

fn comparison_button<'a>(
    label: &'a str,
    operator: crate::scheme::ComparisonOperator,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::SetComparisonOperator(operator)))
}

fn preview_view<'a>(preview: Option<&'a (FrameId, image::Handle)>) -> Element<'a, Message> {
    preview.map_or_else(
        || text("Preview: no frame").into(),
        |(_, handle)| image(handle.clone()).width(Length::Fill).height(360).into(),
    )
}

fn presentation_view<'a>(
    presentation: Option<&'a InspectionPresentation>,
    handle: Option<&'a (FrameId, image::Handle)>,
) -> Element<'a, Message> {
    let Some(presentation) = presentation else {
        return text("Result: none").into();
    };
    let outcome = presentation_outcome_text(presentation);
    let mut result = column![text(outcome)];
    if let Some((_, handle)) = handle {
        result = result.push(image(handle.clone()).width(320));
    }
    result.into()
}
