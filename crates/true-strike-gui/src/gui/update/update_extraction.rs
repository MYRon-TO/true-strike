use super::*;

fn recovery(shell: &mut Shell, message: String) {
    shell.notice = Some(message.clone());
    shell.workspace.extraction_note = Some(format!("{message}；可重新提取。"));
    shell.workspace.view_candidate = false;
}

pub(super) fn update_extraction(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::NewColorTargetConfirmed(response) => {
            shell.command_in_flight = false;
            let valid = response.as_ref().ok().is_some_and(|candidate| {
                shell
                    .color_extraction
                    .candidate()
                    .is_some_and(|pending| pending.token() == candidate.token())
                    && candidate::color(shell, candidate)
                    && shell.new_stage_editor
                        == Some(operator_editor::OperatorEditorKind::ColorMeanMatch)
            });
            shell.color_extraction.finish_apply();
            shell.workspace.view_candidate = false;
            if valid {
                let candidate = response.expect("checked confirmation");
                shell.insert_form.set_target(
                    candidate.target_h_deg,
                    candidate.target_s,
                    candidate.target_v,
                );
                shell.notice = Some("目标颜色已填入表单，请点击新增阶段。".into());
            } else {
                recovery(shell, "颜色候选确认失败或已过期".into());
            }
            Task::none()
        }
        Message::ExtractColorTarget => extract_color(shell, false),
        Message::ExtractNewColorTarget => extract_color(shell, true),
        Message::ColorTargetExtracted(response) => {
            shell.command_in_flight = false;
            if !matches!(
                shell.color_extraction,
                ColorExtractionState::Extracting { .. }
            ) {
                // Cancellation or source invalidation already supplied a recovery note.
                return match response {
                    ExtractColorTargetResponse::Candidate(c) => {
                        cancel_candidate_task(shell, Some(c.token().clone()))
                    }
                    _ => Task::none(),
                };
            }
            match response {
                ExtractColorTargetResponse::Candidate(candidate) => {
                    shell.workspace.candidate_expired = false;
                    let token = candidate.token().clone();
                    if !candidate::color(shell, &candidate)
                        || !shell.color_extraction.receive(candidate)
                    {
                        shell.color_extraction.extraction_failed();
                        return candidate::expired(shell, token);
                    }
                }
                error => {
                    recovery(shell, extract_color_response_text(&error));
                    shell.color_extraction.extraction_failed();
                }
            }
            Task::none()
        }
        Message::CancelColorTarget => {
            let task = cancel_candidate_task(
                shell,
                shell
                    .color_extraction
                    .candidate()
                    .map(|candidate| candidate.token().clone()),
            );
            shell.color_extraction.cancel();
            recovery(shell, "已取消颜色提取，表单输入已保留".into());
            task
        }
        Message::ConfirmColorTarget => {
            if shell.command_in_flight || shell.modify_observation.is_some() {
                shell.notice = Some("有其他命令正在处理，请稍后再应用候选".into());
                return Task::none();
            }
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(screen) = color_extraction::edit_screen(&runtime.snapshot.screen) else {
                shell.color_extraction = ColorExtractionState::Idle;
                return Task::none();
            };
            let Some(c) = shell.color_extraction.candidate() else {
                return Task::none();
            };
            if !candidate::color(shell, c) {
                return candidate::expired(shell, c.token().clone());
            }
            if shell.new_stage_editor == Some(operator_editor::OperatorEditorKind::ColorMeanMatch) {
                let Some(operator_id) = shell.selected_new_operator.as_ref() else {
                    return Task::none();
                };
                let stage_id =
                    operator_editor::generate_stage_id_for(&screen.draft, operator_id.as_str());
                let Some(candidate) = shell.color_extraction.take_new_candidate(screen, &stage_id)
                else {
                    shell.notice = Some("候选已过期，请重新提取".into());
                    return Task::none();
                };
                let request =
                    crate::application::authoring::ConfirmAuthoring::new(candidate.token().clone());
                shell.color_extraction = ColorExtractionState::Applying(candidate);
                shell.command_in_flight = true;
                let client = runtime.client.clone();
                let id = candidate::Request::start(&mut shell.workspace, screen.mode_session_id);
                Task::perform(
                    async move { client.confirm_color_for_insert(request).await },
                    move |r| {
                        Message::AuthoringReply(
                            id.clone(),
                            Box::new(Message::NewColorTargetConfirmed(r)),
                        )
                    },
                )
            } else {
                let mutation = shell
                    .color_extraction
                    .confirm(screen, shell.stage_selection.selected());
                match mutation {
                    Some(mutation) => update(shell, Message::SubmitMutation(mutation)),
                    None => {
                        shell.notice = Some("候选已过期，请重新提取".into());
                        Task::none()
                    }
                }
            }
        }
        Message::SelectNewOperator(operator_id) => {
            if shell.new_stage_editor.is_none() && !operator_editor::editor_locked(shell) {
                shell.selected_new_operator = Some(operator_id);
                shell.notice = None;
            }
            Task::none()
        }
        Message::AddSelectedOperator => {
            if shell.edit_channel.is_none()
                || operator_editor::editor_locked(shell)
                || shell.new_stage_editor.is_some()
                || shell.shape_authoring.is_active()
                || !matches!(shell.color_extraction, ColorExtractionState::Idle)
            {
                return Task::none();
            }
            let Some(operator_id) = shell.selected_new_operator.as_ref() else {
                return Task::none();
            };
            match shell.started.as_ref().and_then(|runtime| {
                operator_editor::OperatorEditorKind::from_catalog(
                    &runtime._editor_catalog,
                    operator_id,
                )
            }) {
                Some(operator_editor::OperatorEditorKind::ColorMeanMatch) => {
                    shell.workspace.generation += 1;
                    shell.new_stage_editor =
                        Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
                    shell.insert_form = ColorMeanMatchForm::default();
                    shell.insert_display_name = operator_editor::OperatorEditorKind::ColorMeanMatch
                        .default_display_name()
                        .into();
                    shell.roi_selection.cancel();
                    shell.notice = Some("请填写颜色参数，可在预览中框选 ROI".into());
                }
                Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch) => {
                    let Some(Screen::Edit(screen)) = shell
                        .started
                        .as_ref()
                        .map(|runtime| &runtime.snapshot.screen)
                    else {
                        return Task::none();
                    };
                    if shell.shape_authoring.begin_new_roi(
                        screen.mode_session_id,
                        screen.draft.draft_version,
                        !matches!(shell.color_extraction, ColorExtractionState::Idle),
                    ) {
                        shell.workspace.generation += 1;
                        shell.new_stage_editor =
                            Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
                        shell.shape_form = ShapeTemplateMatchForm::default();
                        shell.shape_display_name =
                            operator_editor::OperatorEditorKind::ShapeTemplateMatch
                                .default_display_name()
                                .into();
                        shell.shape_form_provenance = None;
                        shell.roi_selection.cancel();
                        shell.notice = Some("请填写轮廓参数和搜索区域，再明确点击提取".into());
                    }
                }
                None => {
                    shell.notice = Some("当前版本不支持该算子的新增表单".into());
                }
            }
            Task::none()
        }
        Message::CancelNewStage => {
            let token = shell
                .shape_authoring
                .candidate()
                .map(|c| c.token().clone())
                .or_else(|| {
                    shell
                        .color_extraction
                        .candidate()
                        .map(|c| c.token().clone())
                });
            cancel_new_stage(shell);
            cancel_candidate_task(shell, token)
        }
        Message::EditShapeField(field, value) => {
            set_shape_field(&mut shell.shape_form, field, value);
            Task::none()
        }
        Message::SetShapeToleranceMode(mode) => {
            shell.shape_form.set_tolerance_edit_mode(mode);
            Task::none()
        }
        Message::SetShapeTolerancePercent(percent) => {
            shell.shape_form.set_tolerance_percent(percent);
            Task::none()
        }
        Message::EditShapeTolerancePercent(text) => {
            shell.shape_form.edit_tolerance_percent(text);
            Task::none()
        }
        Message::EditShapeDisplayName(value) => {
            shell.shape_display_name = value;
            Task::none()
        }
        Message::ExtractNewShape => extract_shape(shell, None),
        Message::ExtractExistingShape => {
            extract_shape(shell, shell.stage_selection.selected().cloned())
        }
        Message::ShapeExtracted(generation, response) => {
            shell.command_in_flight = false;
            if !matches!(shell.shape_authoring, ShapeAuthoringState::Extracting { generation: active, .. } if active == generation)
            {
                return match response {
                    ExtractShapeTemplateResponse::Candidate(c) => {
                        cancel_candidate_task(shell, Some(c.token().clone()))
                    }
                    _ => Task::none(),
                };
            }
            match response {
                ExtractShapeTemplateResponse::Candidate(candidate) => {
                    shell.workspace.candidate_expired = false;
                    let token = candidate.token().clone();
                    if !candidate::shape(shell, &candidate)
                        || !shell.shape_authoring.receive(generation, candidate)
                    {
                        shell.shape_authoring.extraction_failed(generation);
                        return candidate::expired(shell, token);
                    }
                }
                error => {
                    recovery(shell, shape_extraction_response_text(&error));
                    shell.shape_authoring.extraction_failed(generation);
                }
            }
            Task::none()
        }
        Message::CancelShapeAuthoring => {
            shell.roi_selection.cancel();
            let token = shell.shape_authoring.candidate().map(|c| c.token().clone());
            shell.shape_authoring.cancel();
            candidate::resume_shape(shell);
            recovery(shell, "已取消轮廓提取，表单输入已保留".into());
            cancel_candidate_task(shell, token)
        }
        Message::ConfirmShapeCandidate => confirm_shape(shell),
        Message::SubmitShapeParameters => submit_shape_parameters(shell),
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}

fn cancel_new_stage(shell: &mut Shell) {
    shell.workspace.new_stage = false;
    shell.workspace.candidate_expired = false;
    shell.workspace.extraction_note = None;
    shell.workspace.view_candidate = false;
    shell.new_stage_editor = None;
    shell.color_extraction.cancel();
    shell.shape_authoring.cancel();
    shell.roi_selection.cancel();
    shell.selected_new_operator = None;
    shell.pending_insert_stage_id = None;
    refresh::sync_selected_shape(shell);
}
fn extract_color(shell: &mut Shell, new_stage: bool) -> Task<Message> {
    if !operator_editor::supports_authoring(
        shell,
        if new_stage {
            None
        } else {
            shell.stage_selection.selected()
        },
        crate::application::editing::OperatorAuthoringCapability::ColorTarget,
    ) {
        return Task::none();
    }
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Some(screen) = color_extraction::edit_screen(&runtime.snapshot.screen) else {
        return Task::none();
    };
    if shell.edit_preview().is_none()
        || shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_active()
    {
        return Task::none();
    }

    let source = if new_stage {
        let Some(operator_id) = shell.selected_new_operator.as_ref() else {
            return Task::none();
        };
        if shell.new_stage_editor != Some(operator_editor::OperatorEditorKind::ColorMeanMatch)
            || matches!(shell.roi_selection, RoiSelection::Dragging { .. })
        {
            return Task::none();
        }
        let Ok(roi) = shell.insert_form.roi() else {
            shell.notice = Some("ROI 格式错误，请先填写或框选有效区域".into());
            return Task::none();
        };
        ColorExtractionSource::NewStage {
            channel_id: shell.edit_channel.clone().expect("preview has channel"),
            stage_id: operator_editor::generate_stage_id_for(&screen.draft, operator_id.as_str()),
            roi,
        }
    } else {
        if matches!(shell.roi_selection, RoiSelection::Dragging { .. })
            || shell.new_stage_editor.is_some()
            || shell.workspace.new_stage
        {
            return Task::none();
        }
        let Some(stage_id) = shell.stage_selection.selected().cloned() else {
            return Task::none();
        };
        if !edit::stages(&screen.draft, shell.edit_channel.as_ref())
            .iter()
            .any(|stage| {
                stage.stage_id == stage_id
                    && matches!(
                        screen.draft.editors.get(&stage.stage_id),
                        Some(EditorValues::Color(_))
                    )
            })
        {
            return Task::none();
        }
        ColorExtractionSource::ExistingStage { stage_id }
    };

    let stage_id = source.stage_id().clone();
    if !shell
        .color_extraction
        .begin(stage_id, screen.draft.draft_version)
    {
        return Task::none();
    }
    shell.command_in_flight = true;
    let version = screen.draft.draft_version;
    let client = runtime.client.clone();
    shell.workspace.extraction_note = None;
    shell.workspace.candidate_expired = false;
    let id = candidate::Request::start(&mut shell.workspace, screen.mode_session_id);
    Task::perform(
        async move { client.extract_color_target_from(version, source).await },
        move |r| Message::AuthoringReply(id.clone(), Box::new(Message::ColorTargetExtracted(r))),
    )
}

fn set_shape_field(form: &mut ShapeTemplateMatchForm, field: ShapeField, value: String) {
    *match field {
        ShapeField::SearchRoiX => &mut form.search_roi_x,
        ShapeField::SearchRoiY => &mut form.search_roi_y,
        ShapeField::SearchRoiWidth => &mut form.search_roi_width,
        ShapeField::SearchRoiHeight => &mut form.search_roi_height,
        ShapeField::LowThreshold => &mut form.preprocessing.low_threshold,
        ShapeField::HighThreshold => &mut form.preprocessing.high_threshold,
        ShapeField::MaximumTranslationX => &mut form.maximum_translation_x_px,
        ShapeField::MaximumTranslationY => &mut form.maximum_translation_y_px,
        ShapeField::MaximumRotation => &mut form.maximum_rotation_deg,
        ShapeField::MaximumMatchDistance => &mut form.maximum_match_distance,
        ShapeField::MinimumCoverage => &mut form.minimum_edge_coverage,
        ShapeField::MaximumMissingRatio => &mut form.maximum_missing_ratio,
        ShapeField::SearchRoi => return,
    } = value;
    if matches!(
        field,
        ShapeField::MaximumMatchDistance
            | ShapeField::MinimumCoverage
            | ShapeField::MaximumMissingRatio
    ) {
        form.refresh_tolerance_percent_state();
    }
}

fn extract_shape(shell: &mut Shell, stage_id: Option<StageId>) -> Task<Message> {
    if !operator_editor::supports_authoring(
        shell,
        stage_id.as_ref(),
        crate::application::editing::OperatorAuthoringCapability::ShapeTemplate,
    ) {
        return Task::none();
    }
    let (search_roi, preprocessing) = match shell.shape_form.extraction_values() {
        Ok(v) => v,
        Err(e) => {
            recovery(shell, e.message.into());
            return Task::none();
        }
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_busy()
        || !matches!(shell.color_extraction, ColorExtractionState::Idle)
        || shell.edit_preview().is_none()
    {
        return Task::none();
    }
    let source = match stage_id {
        Some(stage_id) => ShapeExtractionSource::ExistingStage {
            stage_id,
            search_roi,
            preprocessing,
        },
        None => ShapeExtractionSource::NewStage {
            channel_id: shell.edit_channel.clone().expect("preview has channel"),
            search_roi,
            preprocessing,
        },
    };
    let Some(generation) = shell.shape_authoring.begin_extraction(
        screen.mode_session_id,
        screen.draft.draft_version,
        source.clone(),
        false,
    ) else {
        return Task::none();
    };
    shell.command_in_flight = true;
    let client = runtime.client.clone();
    let version = screen.draft.draft_version;
    shell.workspace.extraction_note = None;
    shell.workspace.candidate_expired = false;
    let id = candidate::Request::start(&mut shell.workspace, screen.mode_session_id);
    Task::perform(
        async move {
            (
                generation,
                client.extract_shape_template(version, source).await,
            )
        },
        move |(generation, response)| {
            Message::AuthoringReply(
                id.clone(),
                Box::new(Message::ShapeExtracted(generation, response)),
            )
        },
    )
}

fn confirm_shape(shell: &mut Shell) -> Task<Message> {
    if shell.command_in_flight || shell.modify_observation.is_some() {
        return Task::none();
    }
    let Some(candidate) = shell.shape_authoring.candidate().cloned() else {
        return Task::none();
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    if !candidate::shape(shell, &candidate) {
        return candidate::expired(shell, candidate.token().clone());
    }
    let Ok(mutation) = shape_confirmation_request(
        &screen.draft,
        &candidate,
        &shell.shape_form,
        &shell.shape_display_name,
    ) else {
        shell.notice = Some("请检查匹配参数后再次确认新增。".into());
        return Task::none();
    };
    let EditRequest::ConfirmShape { stage_id, .. } = &mutation else {
        unreachable!();
    };
    let began = if candidate.token().stage_id().is_none() {
        shell.shape_authoring.begin_apply_insert(stage_id.clone())
    } else {
        shell.shape_authoring.begin_apply_replacement()
    };
    if !began {
        return Task::none();
    }
    if candidate.token().stage_id().is_none() {
        shell.pending_insert_stage_id = Some(stage_id.clone());
    }
    update(shell, Message::SubmitMutation(mutation))
}

fn submit_shape_parameters(shell: &mut Shell) -> Task<Message> {
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_active()
        || !matches!(shell.color_extraction, ColorExtractionState::Idle)
    {
        return Task::none();
    }
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    let Some(stage_id) = shell.stage_selection.selected().cloned() else {
        return Task::none();
    };
    let Some(stage) = edit::stages(&screen.draft, shell.edit_channel.as_ref())
        .iter()
        .find(|stage| {
            stage.stage_id == stage_id
                && matches!(
                    screen.draft.editors.get(&stage.stage_id),
                    Some(EditorValues::Shape(..))
                )
        })
    else {
        return Task::none();
    };
    let values = match shell.shape_form.edit_values() {
        Ok(values) => values,
        Err(_) => {
            shell.notice = Some("轮廓参数格式错误，请检查搜索区域、阈值和匹配范围".into());
            return Task::none();
        }
    };
    let mutation = EditRequest::UpdateShape {
        stage_id: stage.stage_id.clone(),
        values,
    };
    update(shell, Message::SubmitMutation(mutation))
}
