use super::*;
use iced::widget::column;

fn toggle(state: &Feedback, category: Category) -> Element<'static, Message> {
    let label = if state.details[category as usize] {
        "收起详情"
    } else {
        "展开详情"
    };
    style::compact_action(label, Some(Message::Feedback(Action::Details(category)))).into()
}

pub(super) fn extraction(shell: &Shell, edit: &EditScreenSnapshot) -> Element<'static, Message> {
    let (token, roi, summary, extra) = if let Some(c) = shell.color_extraction.candidate() {
        (
            c.token(),
            &c.source_roi,
            format!(
                "HSV 均值 · H {:.2}° · S {:.4} · V {:.4}",
                c.target_h_deg, c.target_s, c.target_v
            ),
            format!(
                "RGB 均值 · {:.2} / {:.2} / {:.2} · 像素数 {}",
                c.mean_r, c.mean_g, c.mean_b, c.pixel_count
            ),
        )
    } else if let Some(c) = shell.shape_authoring.candidate() {
        let p = &c.preview;
        (
            c.token(),
            &c.search_roi,
            format!("有效边缘 {} · 密度 {:.4}", p.edge_count, p.edge_density),
            format!(
                "原始边缘 {} · 边界过滤 {}（{:.2}%）",
                p.raw_edge_count,
                p.border_filtered_edge_count,
                100.0 * p.border_filtered_edge_ratio
            ),
        )
    } else {
        let note = if shell.workspace.candidate_expired {
            "候选已失效，请重新提取"
        } else if shell.color_extraction.is_busy() || shell.shape_authoring.is_busy() {
            "正在提取…"
        } else {
            shell
                .workspace
                .extraction_note
                .as_deref()
                .unwrap_or("暂无待确认候选")
        };
        return style::muted(note).into();
    };
    let channel = edit
        .draft
        .channels
        .iter()
        .find(|c| &c.channel_id == token.channel_id());
    let name = channel.map_or(token.channel_id().as_str(), |c| c.display_name.as_str());
    let stage = token.stage_id().map_or_else(
        || "新建阶段".to_owned(),
        |id| {
            channel
                .and_then(|c| c.stages.iter().find(|s| &s.stage_id == id))
                .map_or_else(
                    || id.as_str().to_owned(),
                    |s| format!("{} ({})", s.display_name, id.as_str()),
                )
        },
    );
    let mut body = column![
        style::section_title(format!(
            "{name} ({}) › {stage}",
            token.channel_id().as_str()
        )),
        style::controls::badge("候选待确认", style::controls::Badge::Pending),
        style::body(format!("固定帧 #{}", token.frame_id().get())),
        style::body(summary),
        row![
            style::compact_action(
                "查看候选",
                Some(Message::Workspace(workspace::Action::ViewCandidate(true)))
            ),
            toggle(&shell.feedback, Category::Extraction)
        ]
        .spacing(6)
        .wrap()
    ]
    .spacing(6);
    if shell.feedback.details[Category::Extraction as usize] {
        body = body
            .push(style::body(format!(
                "来源 ROI（归一化）· X {:.4} · Y {:.4} · 宽 {:.4} · 高 {:.4}",
                roi.x, roi.y, roi.width, roi.height
            )))
            .push(style::body(extra));
    }
    body.into()
}

pub(super) fn validation_detail(location: &crate::scheme::ConfigLocation) -> String {
    use crate::scheme::{
        ConfigLocation, DecisionRuleLocation, ExpressionPathSegment as E,
        ParameterPathSegment as P, StageLocation,
    };
    let mut parts = vec![texts::config_location_text(location)];
    match location {
        ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(path)) => {
            parts.push("根节点".into());
            parts.extend(path.segments.iter().map(|s| match s {
                E::Operand => "操作数".into(),
                E::OperandAt(i) => format!("操作数 {}", i.saturating_add(1)),
                E::Left => "左侧".into(),
                E::Right => "右侧".into(),
                E::Operator => "运算符".into(),
                E::LiteralType => "常量类型".into(),
                E::LiteralValue => "常量值".into(),
                E::ReferenceStageId => "引用阶段".into(),
                E::ReferenceFieldId => "引用字段".into(),
            }));
        }
        ConfigLocation::Stage {
            location: StageLocation::Parameters(path),
            ..
        } => {
            parts.extend(path.segments.iter().map(|s| match s {
                P::Field(id) => id.as_str().to_owned(),
                P::Index(i) => format!("[{i}]"),
                P::ReferenceStageId => "引用阶段".into(),
                P::ReferenceFieldId => "引用字段".into(),
            }));
        }
        _ => {}
    }
    parts.join(" › ")
}
pub(super) fn issues(shell: &Shell, edit: &EditScreenSnapshot) -> Element<'static, Message> {
    let state = &shell.feedback;
    let open = state.details[Category::Issues as usize];
    let mut body = column![].spacing(6);
    if let Some(error) = &shell.edit_error {
        body = body
            .push(style::section_title("校验 · 首个问题"))
            .push(style::body(error.message.clone()))
            .push(style::muted("修正后请重新校验"));
        if open {
            body = body.push(style::muted(format!("位置：{}", state.validation_detail)));
        }
    }
    if let Some(reason) = &state.acquisition {
        body = body
            .push(style::section_title("采集 · 本次请求"))
            .push(style::body(reason.clone()));
    }
    for id in &state.interrupted {
        let name = edit
            .draft
            .channels
            .iter()
            .find(|c| &c.channel_id == id)
            .map_or(id.as_str(), |c| c.display_name.as_str());
        body = body
            .push(style::section_title(format!(
                "采集 · {name} ({})",
                id.as_str()
            )))
            .push(style::body("采集中断，请检查设备连接并重新配对"));
        if open
            && let Some(camera) = shell
                .started
                .as_ref()
                .and_then(|r| r.snapshot.camera_status.get(id))
        {
            body = body.push(style::muted(format!("设备节点：{}", camera.device_id)));
        }
    }
    if let Some(request) = &shell.inspection_request
        && state.timeout
    {
        body = body
            .push(style::section_title("执行 · 超时"))
            .push(style::body(format!(
                "{}，请重试",
                request.summary(edit.latest_accepted.as_ref())
            )));
    }
    if let (Some(p), Some(source)) = (&edit.presentation, &edit.presentation_source)
        && let InspectionPresentationOutcome::Failed(error) = p.outcome()
    {
        body = body
            .push(style::section_title(format!(
                "执行 · 最近结果 #{}",
                p.metadata().inspection_id().get()
            )))
            .push(style::body(failure(p, source, error)));
        if open {
            body = body.push(style::muted(format!(
                "方案 {} · 修订 {}",
                p.metadata().scheme_id().as_str(),
                p.metadata().scheme_revision()
            )));
        }
    }
    if !state.has_issues(shell.edit_error.as_ref(), edit) {
        return style::muted("暂无问题").into();
    }
    body.push(toggle(state, Category::Issues)).into()
}

fn field(id: &str, kind: &str, open: bool) -> String {
    let detail = if open {
        let unit = match stages::unit(id).trim() {
            "" => "无单位",
            value => value,
        };
        format!(" · {id} · {unit}")
    } else {
        String::new()
    };
    format!("{} · {kind}{detail}", stages::label(id))
}

pub(super) fn reference(shell: &Shell, edit: &EditScreenSnapshot) -> Element<'static, Message> {
    let catalog = &shell
        .started
        .as_ref()
        .expect("edit runtime")
        ._editor_catalog;
    let open = shell.feedback.details[Category::Reference as usize];
    let mut body = column![toggle(&shell.feedback, Category::Reference)].spacing(6);
    for channel in &edit.draft.channels {
        for stage in channel.stages.iter().filter(|s| s.enabled) {
            body = body.push(style::section_title(format!(
                "{} ({}) › {} ({})",
                channel.display_name,
                channel.channel_id.as_str(),
                stage.display_name,
                stage.stage_id.as_str()
            )));
            let Some(entry) = catalog.entry(&stage.operator_id) else {
                body = body.push(style::muted("算子目录中无此阶段的字段信息"));
                continue;
            };
            body = body.push(style::muted(if entry.decision_fields.is_empty() {
                "无可引用输出"
            } else {
                "可引用输出"
            }));
            for f in &entry.decision_fields {
                body = body.push(style::body(field(
                    f.field_id.as_str(),
                    &format!("{:?}", f.value_type),
                    open,
                )));
            }
            // Only the two built-in measurement contracts are known to the GUI.
            let measurements = match stage.operator_id.as_str() {
                "color_mean_match" => stages::COLOR,
                "shape_template_match" => stages::SHAPE,
                _ => &[],
            };
            let mut only = measurements
                .iter()
                .filter(|id| {
                    !entry
                        .decision_fields
                        .iter()
                        .any(|f| f.field_id.as_str() == **id)
                })
                .peekable();
            if only.peek().is_some() {
                body = body.push(style::muted("仅供测量 · 不可引用"));
            }
            for &id in only {
                body = body.push(style::body(field(
                    id,
                    if id == "pixel_count" {
                        "Int64"
                    } else {
                        "Float64"
                    },
                    open,
                )));
            }
        }
    }
    if edit
        .draft
        .channels
        .iter()
        .all(|c| c.stages.iter().all(|s| !s.enabled))
    {
        return style::muted("暂无已启用阶段").into();
    }
    body.into()
}
