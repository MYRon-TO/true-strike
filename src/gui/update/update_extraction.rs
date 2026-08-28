use super::*;

pub(super) fn update_extraction(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::ExtractColorTarget => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(screen) = color_extraction::edit_screen(&runtime.snapshot.screen) else {
                return Task::none();
            };
            let Some(stage_id) = shell.stage_selection.selected().cloned() else {
                return Task::none();
            };
            let eligible = shell.preview.is_some()
                && !shell.command_in_flight
                && shell.modify_observation.is_none()
                && matches!(shell.roi_selection, RoiSelection::Idle)
                && !shell.shape_authoring.is_active()
                && screen.draft.stages.iter().any(|stage| {
                    stage.stage_id == stage_id
                        && stage.operator_id.as_str() == form::COLOR_MEAN_MATCH_OPERATOR_ID
                });
            if !eligible
                || !shell
                    .color_extraction
                    .begin(stage_id.clone(), screen.draft.draft_version)
            {
                return Task::none();
            }
            shell.command_in_flight = true;
            let version = screen.draft.draft_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.extract_color_target(version, stage_id).await },
                Message::ColorTargetExtracted,
            )
        }
        Message::ColorTargetExtracted(response) => {
            shell.command_in_flight = false;
            if !matches!(
                shell.color_extraction,
                ColorExtractionState::Extracting { .. }
            ) {
                shell.color_extraction = ColorExtractionState::Idle;
                shell.notice = Some("提取响应已过期，请重新提取".into());
                return Task::none();
            }
            match response {
                ExtractColorTargetResponse::Candidate(candidate) => {
                    if !shell.color_extraction.receive(candidate) {
                        shell.color_extraction.extraction_failed();
                    }
                }
                error => {
                    shell.notice = Some(extract_color_response_text(&error));
                    shell.color_extraction.extraction_failed();
                }
            }
            Task::none()
        }
        Message::CancelColorTarget => {
            shell.color_extraction.cancel();
            Task::none()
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
        Message::BeginNewColor => {
            if operator_editor::editor_locked(shell)
                || shell.new_stage_editor.is_some()
                || shell.shape_authoring.is_active()
            {
                return Task::none();
            }
            shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
            shell.insert_form = ColorMeanMatchForm::default();
            shell.insert_display_name = operator_editor::OperatorEditorKind::ColorMeanMatch
                .default_display_name()
                .into();
            shell.roi_selection.cancel();
            shell.notice = Some("请填写颜色参数，可在预览中框选 ROI".into());
            Task::none()
        }
        Message::CancelNewStage => {
            shell.new_stage_editor = None;
            shell.shape_authoring.cancel();
            shell.roi_selection.cancel();
            Task::none()
        }
        Message::BeginNewShape => {
            let Some(Screen::Edit(screen)) = shell.started.as_ref().map(|r| &r.snapshot.screen)
            else {
                return Task::none();
            };
            if shell.shape_authoring.begin_new_roi(
                screen.mode_session_id,
                screen.draft.draft_version,
                !matches!(shell.color_extraction, ColorExtractionState::Idle),
            ) {
                shell.new_stage_editor =
                    Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
                shell.shape_form = ShapeTemplateMatchForm::default();
                shell.shape_display_name = operator_editor::OperatorEditorKind::ShapeTemplateMatch
                    .default_display_name()
                    .into();
                shell.roi_selection.cancel();
                shell.notice = Some("请填写轮廓参数和搜索区域，再明确点击提取".into());
            }
            Task::none()
        }
        Message::EditShapeField(field, value) => {
            set_shape_field(&mut shell.shape_form, field, value);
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
            match response {
                ExtractShapeTemplateResponse::Candidate(candidate) => {
                    if !shell.shape_authoring.receive(generation, candidate) {
                        shell.notice = Some("提取响应已过期，请重新提取".into());
                    }
                }
                error => {
                    shell.notice = Some(shape_extraction_response_text(&error));
                    shell.shape_authoring.extraction_failed(generation);
                }
            }
            Task::none()
        }
        Message::CancelShapeAuthoring => {
            shell.shape_authoring.cancel();
            shell.roi_selection.cancel();
            if shell.new_stage_editor
                == Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch)
            {
                shell.new_stage_editor = None;
            }
            Task::none()
        }
        Message::ConfirmShapeCandidate => confirm_shape(shell),
        Message::SubmitShapeParameters => submit_shape_parameters(shell),
        _ => unreachable!("message dispatched to the wrong update category"),
    }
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
}

fn extract_shape(shell: &mut Shell, stage_id: Option<StageId>) -> Task<Message> {
    let Ok(values) = shell.shape_form.authoring_values() else {
        shell.notice = Some("轮廓参数格式错误，请检查搜索区域、阈值和匹配范围".into());
        return Task::none();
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
        || shell.preview.is_none()
    {
        return Task::none();
    }
    let preprocessing = ShapePreprocessing {
        low_threshold: values.thresholds.low,
        high_threshold: values.thresholds.high,
    };
    let source = match stage_id {
        Some(stage_id) => ShapeExtractionSource::ExistingStage {
            stage_id,
            search_roi: values.search_roi,
            preprocessing,
        },
        None => ShapeExtractionSource::NewStage {
            search_roi: values.search_roi,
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
    Task::perform(
        async move {
            (
                generation,
                client.extract_shape_template(version, source).await,
            )
        },
        |(generation, response)| Message::ShapeExtracted(generation, response),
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
    let Ok(mutation) = candidate_mutation(
        &screen.draft,
        &candidate,
        &shell.shape_form,
        &shell.shape_display_name,
    ) else {
        shell.notice = Some("候选的搜索区域或阈值已被修改，请重新提取".into());
        return Task::none();
    };
    let began = match &mutation {
        DraftMutation::InsertStage { stage, .. } => shell
            .shape_authoring
            .begin_apply_insert(stage.stage_id.clone()),
        DraftMutation::ReplaceStageParameters { .. } => {
            shell.shape_authoring.begin_apply_replacement()
        }
        _ => unreachable!("shape candidate creates one stage mutation"),
    };
    if !began {
        return Task::none();
    }
    if candidate.optional_source_stage_id.is_none() {
        shell.new_stage_editor = None;
        shell.roi_selection.cancel();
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
    let Some(stage) = screen.draft.stages.iter().find(|stage| {
        stage.stage_id == stage_id
            && stage.operator_id.as_str() == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
    }) else {
        return Task::none();
    };
    let mutation = match ordinary_shape_mutation(stage, &shell.shape_form) {
        Ok(mutation) => mutation,
        Err(()) => {
            shell.notice = Some("轮廓参数格式错误，请检查搜索区域、阈值和匹配范围".into());
            return Task::none();
        }
    };
    update(shell, Message::SubmitMutation(mutation))
}
