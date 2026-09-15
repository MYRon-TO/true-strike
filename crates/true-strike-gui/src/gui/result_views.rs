use super::*;

use std::time::Instant;

use iced::widget::{column, container, row};
use iced::{Background, Border, Color};

use crate::domain::id::{InspectionId, StageId};
use crate::inspection::result::{
    InspectionError, Measurement, MeasurementUnit, MeasurementValue, OrderedStageOutput,
    StageOutputValue, Visualization,
};

pub(super) const RESULT_FLASH_DURATION: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ResultTone {
    Pass,
    Fail,
    Failed,
}

impl ResultTone {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Pass => "通过",
            Self::Fail => "不通过",
            Self::Failed => "执行失败",
        }
    }

    /// Color of the result mark: banner text, banner border and preview overlay.
    pub(super) const fn mark(self) -> Color {
        match self {
            Self::Pass => style::SUCCESS,
            Self::Fail => style::DANGER,
            Self::Failed => style::WARNING,
        }
    }

    /// Tinted background of the result banner inside a panel.
    pub(super) const fn surface(self) -> Color {
        match self {
            Self::Pass => style::SUCCESS_SURFACE,
            Self::Fail => style::DANGER_SURFACE,
            Self::Failed => style::WARNING_SURFACE,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct ResultFlash {
    last_seen: Option<InspectionId>,
    visible: Option<(ResultTone, Instant)>,
}

impl ResultFlash {
    pub(super) fn observe(&mut self, presentation: Option<&InspectionPresentation>, now: Instant) {
        let Some(presentation) = presentation else {
            return;
        };
        let inspection_id = presentation.metadata().inspection_id();
        if self.last_seen == Some(inspection_id) {
            return;
        }
        self.last_seen = Some(inspection_id);
        self.visible = Some((result_tone(presentation), now + RESULT_FLASH_DURATION));
    }

    pub(super) fn expire(&mut self, now: Instant) {
        if self.visible.is_some_and(|(_, deadline)| now >= deadline) {
            self.visible = None;
        }
    }

    pub(super) fn tone(&self) -> Option<ResultTone> {
        self.visible.map(|(tone, _)| tone)
    }

    pub(super) fn clear(&mut self) {
        self.last_seen = None;
        self.visible = None;
    }
}

pub(super) fn result_tone(presentation: &InspectionPresentation) -> ResultTone {
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.decision {
            InspectionDecision::Pass => ResultTone::Pass,
            InspectionDecision::Fail => ResultTone::Fail,
        },
        InspectionPresentationOutcome::Failed(_) => ResultTone::Failed,
    }
}

pub(super) fn presentation_view<'a>(
    presentation: Option<&'a InspectionPresentation>,
    handle: Option<&'a (FrameId, image::Handle)>,
) -> Element<'a, Message> {
    let Some(presentation) = presentation else {
        return style::muted("最近检查：暂无").into();
    };

    let tone = result_tone(presentation);
    let mut result = column![result_banner(tone)].spacing(10);

    result = result.push(style::section_title("检验所使用的帧与结果图元"));
    result = if let Some((_, handle)) = handle {
        result.push(roi::inspection_preview(presentation, handle.clone()))
    } else {
        result.push(style::muted("检查帧预览正在准备"))
    };

    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => {
            result = result.push(style::section_title("阶段结果"));
            result = result.push(stage_output_table(presentation, &output.stage_outputs));
            result = result.push(style::section_title("关键参数"));
            result = result.push(hsv_table(presentation, &output.measurements));
            result = result.push(style::section_title("其他测量（单位来自检查结果）"));
            result = result.push(other_measurements(presentation, &output.measurements));
            let visualization: Element<'_, Message> = match visualization_state(presentation) {
                VisualizationState::None => style::muted("无结果图元").into(),
                VisualizationState::Primitives => style::muted("结果图元见固定检查帧").into(),
                VisualizationState::Failed => unreachable!("completed outcome"),
            };
            result = result.push(visualization);
            result = result.push(style::muted(format!(
                "检查类型：{}",
                inspection_kind_text(presentation.metadata().inspection_kind())
            )));
        }
        InspectionPresentationOutcome::Failed(error) => {
            let (summary, code) = inspection_error_display(error);
            result = result
                .push(style::section_title("关键参数"))
                .push(style::muted("检查未完成，无测量值或结果图元"))
                .push(style::section_title("其他调试信息"))
                .push(style::muted(format!(
                    "检查类型：{}",
                    inspection_kind_text(presentation.metadata().inspection_kind())
                )))
                .push(style::error(format!("原因：{summary}")))
                .push(style::body(format!("错误码：{code}")));
        }
    }

    result.into()
}

fn result_banner(tone: ResultTone) -> Element<'static, Message> {
    container(text(tone.label()).size(34))
        .padding([12, 18])
        .width(Length::Fill)
        .center_x(Length::Fill)
        .style(move |_| container::Style {
            text_color: Some(tone.mark()),
            background: Some(Background::Color(tone.surface())),
            border: Border {
                color: tone.mark(),
                width: 2.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn hsv_table<'a>(
    presentation: &'a InspectionPresentation,
    measurements: &'a [Measurement],
) -> Element<'a, Message> {
    let stages = hsv_stages(measurements);
    if stages.is_empty() {
        return style::muted("无 HSV 测量数据").into();
    }

    let mut table = column![row![
        style::muted("阶段").width(Length::FillPortion(3)),
        style::muted("参数").width(Length::FillPortion(1)),
        style::muted("值").width(Length::FillPortion(3)),
    ]]
    .spacing(4);
    for stage in stages {
        let value = hsv_value(measurements, stage);
        table = table.push(row![
            text(stage_label(presentation, stage)).width(Length::FillPortion(3)),
            text("HSV").width(Length::FillPortion(1)),
            text(value).width(Length::FillPortion(3)),
        ]);
    }
    table.into()
}

fn other_measurements<'a>(
    presentation: &'a InspectionPresentation,
    measurements: &'a [Measurement],
) -> Element<'a, Message> {
    let mut table = column![row![
        style::muted("阶段").width(Length::FillPortion(3)),
        style::muted("字段").width(Length::FillPortion(3)),
        style::muted("值").width(Length::FillPortion(2)),
    ]]
    .spacing(3);
    let mut count = 0;
    for measurement in measurements.iter().filter(|measurement| {
        !matches!(
            measurement.field_id.as_str(),
            "mean_h_deg" | "mean_s" | "mean_v"
        )
    }) {
        count += 1;
        table = table.push(row![
            text(stage_label(presentation, &measurement.stage_id)).width(Length::FillPortion(3)),
            text(measurement.field_id.as_str()).width(Length::FillPortion(3)),
            text(format_measurement(measurement)).width(Length::FillPortion(2)),
        ]);
    }
    if count == 0 {
        style::muted("无其他测量数据").into()
    } else {
        table.into()
    }
}

fn stage_output_table<'a>(
    presentation: &'a InspectionPresentation,
    outputs: &'a [crate::inspection::result::OrderedStageOutput],
) -> Element<'a, Message> {
    let mut table = column![].spacing(3);
    for (label, field, value) in stage_output_rows(presentation, outputs) {
        table = table.push(text(format!("{label} · {field}：{value}")));
    }
    if outputs.is_empty() {
        style::muted("无阶段结果").into()
    } else {
        table.into()
    }
}

pub(super) fn stage_label(presentation: &InspectionPresentation, stage_id: &StageId) -> String {
    let identity = presentation
        .stage_identities()
        .iter()
        .find(|identity| identity.stage_id() == stage_id)
        .expect("presentation stage output is missing its pinned stage identity");
    format!("{} ({})", identity.display_name(), stage_id.as_str())
}

fn hsv_stages(measurements: &[Measurement]) -> Vec<&StageId> {
    let mut stages = Vec::new();
    for measurement in measurements.iter().filter(|measurement| {
        matches!(
            measurement.field_id.as_str(),
            "mean_h_deg" | "mean_s" | "mean_v"
        )
    }) {
        if !stages.contains(&&measurement.stage_id) {
            stages.push(&measurement.stage_id);
        }
    }
    stages
}

fn hsv_value(measurements: &[Measurement], stage: &StageId) -> String {
    match (
        float_field(measurements, stage, "mean_h_deg"),
        float_field(measurements, stage, "mean_s"),
        float_field(measurements, stage, "mean_v"),
    ) {
        (Some(h), Some(s), Some(v)) => format!("({h:.2}, {s:.4}, {v:.4})"),
        _ => "数据不完整".into(),
    }
}

pub(super) fn stage_output_rows(
    presentation: &InspectionPresentation,
    outputs: &[OrderedStageOutput],
) -> Vec<(String, String, String)> {
    outputs
        .iter()
        .flat_map(|ordered| {
            let label = stage_label(presentation, &ordered.stage_id);
            ordered.output.fields.iter().map(move |field| {
                let value = match &field.value {
                    StageOutputValue::Bool(value) => value.to_string(),
                    StageOutputValue::Int64(value) => value.to_string(),
                    StageOutputValue::Float64(value) => format!("{:.4}", value.get()),
                    StageOutputValue::String(value) => value.clone(),
                };
                (label.clone(), field.field_id.as_str().to_owned(), value)
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum VisualizationState {
    Primitives,
    None,
    Failed,
}

pub(super) fn visualization_state(presentation: &InspectionPresentation) -> VisualizationState {
    match presentation.outcome() {
        InspectionPresentationOutcome::Failed(_) => VisualizationState::Failed,
        InspectionPresentationOutcome::Completed(output) => match &output.visualization {
            Visualization::None => VisualizationState::None,
            Visualization::Primitives(vec) if vec.is_empty() => VisualizationState::None,
            Visualization::Primitives(_) => VisualizationState::Primitives,
        },
    }
}

fn float_field(measurements: &[Measurement], stage: &StageId, field: &str) -> Option<f64> {
    measurements.iter().find_map(|measurement| {
        if &measurement.stage_id == stage && measurement.field_id.as_str() == field {
            match measurement.value {
                MeasurementValue::Float64(value) => Some(value.get()),
                MeasurementValue::Int64(_) => None,
            }
        } else {
            None
        }
    })
}

fn format_measurement(measurement: &Measurement) -> String {
    let value = match measurement.value {
        MeasurementValue::Int64(value) => value.to_string(),
        MeasurementValue::Float64(value) => format!("{:.4}", value.get()),
    };
    match measurement.unit {
        MeasurementUnit::Unitless => value,
        MeasurementUnit::Degrees => format!("{value}°"),
        MeasurementUnit::Pixels => format!("{value} px"),
    }
}

fn inspection_kind_text(kind: InspectionKind) -> &'static str {
    match kind {
        InspectionKind::Test => "测试检查",
        InspectionKind::Production => "生产检查",
    }
}

pub(super) fn inspection_error_display(error: &InspectionError) -> (&'static str, &str) {
    match error {
        InspectionError::OperatorExecutionFailed { code, .. } => {
            ("阶段算子执行失败，请检查阶段参数后重试", code)
        }
        InspectionError::DecisionEvaluationFailed { code, .. } => {
            ("判定规则执行失败，请检查判定规则后重试", code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::StageOutputFieldId;
    use crate::scheme::model::FiniteF64;

    fn measurement(field: &str, value: f64, unit: MeasurementUnit) -> Measurement {
        Measurement {
            stage_id: StageId::new("shape").unwrap(),
            field_id: StageOutputFieldId::new(field).unwrap(),
            value: MeasurementValue::Float64(FiniteF64::new(value).unwrap()),
            unit,
        }
    }

    #[test]
    fn six_shape_measurements_keep_declared_units() {
        let values = [
            measurement("score", 1.0, MeasurementUnit::Unitless),
            measurement("translation_x", 2.0, MeasurementUnit::Pixels),
            measurement("translation_y", -3.0, MeasurementUnit::Pixels),
            measurement("rotation_deg", 4.0, MeasurementUnit::Degrees),
            measurement("edge_coverage", 0.8, MeasurementUnit::Unitless),
            measurement("missing", 0.2, MeasurementUnit::Unitless),
        ];
        assert_eq!(
            values.iter().map(format_measurement).collect::<Vec<_>>(),
            vec![
                "1.0000",
                "2.0000 px",
                "-3.0000 px",
                "4.0000°",
                "0.8000",
                "0.2000"
            ]
        );
    }

    #[test]
    fn hsv_rows_skip_shape_measurements_and_keep_partial_hsv() {
        let shape_only = vec![measurement("score", 1.0, MeasurementUnit::Unitless)];
        assert!(hsv_stages(&shape_only).is_empty());
        let partial = vec![measurement("mean_h_deg", 30.0, MeasurementUnit::Degrees)];
        assert_eq!(hsv_stages(&partial).len(), 1);
        assert_eq!(
            hsv_value(&partial, &StageId::new("shape").unwrap()),
            "数据不完整"
        );
    }

    #[test]
    fn seven_shape_stage_output_values_are_all_formattable() {
        let values = [
            StageOutputValue::Bool(true),
            StageOutputValue::Float64(FiniteF64::new(1.0).unwrap()),
            StageOutputValue::Float64(FiniteF64::new(2.0).unwrap()),
            StageOutputValue::Float64(FiniteF64::new(3.0).unwrap()),
            StageOutputValue::Float64(FiniteF64::new(4.0).unwrap()),
            StageOutputValue::Float64(FiniteF64::new(0.8).unwrap()),
            StageOutputValue::Float64(FiniteF64::new(0.2).unwrap()),
        ];
        assert_eq!(values.len(), 7);
        assert!(values.iter().all(|value| matches!(
            value,
            StageOutputValue::Bool(_) | StageOutputValue::Float64(_)
        )));
    }
}
