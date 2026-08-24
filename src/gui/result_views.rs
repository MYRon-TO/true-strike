use super::*;

use std::time::Instant;

use iced::widget::{column, container, row};
use iced::{Background, Border, Color};

use crate::domain::id::{InspectionId, StageId};
use crate::inspection::result::{InspectionError, Measurement, MeasurementUnit, MeasurementValue};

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

    pub(super) const fn background(self) -> Color {
        match self {
            Self::Pass => Color::from_rgb(0.02, 0.42, 0.16),
            Self::Fail => Color::from_rgb(0.68, 0.04, 0.06),
            Self::Failed => Color::from_rgb(0.72, 0.28, 0.02),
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
        return text("最近检查：暂无").into();
    };

    let tone = result_tone(presentation);
    let mut result = column![result_banner(tone)].spacing(10);

    result = result.push(text("检验所使用的帧").size(18));
    result = if let Some((_, handle)) = handle {
        result.push(image(handle.clone()).width(Length::Fill))
    } else {
        result.push(text("检查帧预览正在准备"))
    };

    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => {
            result = result.push(text("关键参数").size(18));
            result = result.push(hsv_table(&output.measurements));
            result = result.push(text("其他调试信息").size(18));
            result = result.push(text(format!(
                "检查类型：{}",
                inspection_kind_text(presentation.metadata().inspection_kind())
            )));
            result = result.push(other_measurements(&output.measurements));
        }
        InspectionPresentationOutcome::Failed(error) => {
            let (summary, code) = inspection_error_display(error);
            result = result
                .push(text("关键参数").size(18))
                .push(text("检查未完成，无 HSV 测量值"))
                .push(text("其他调试信息").size(18))
                .push(text(format!(
                    "检查类型：{}",
                    inspection_kind_text(presentation.metadata().inspection_kind())
                )))
                .push(text(format!("原因：{summary}")))
                .push(text(format!("错误码：{code}")));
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
            text_color: Some(Color::WHITE),
            background: Some(Background::Color(tone.background())),
            border: Border {
                color: Color::WHITE,
                width: 2.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn hsv_table<'a>(measurements: &'a [Measurement]) -> Element<'a, Message> {
    let stages = measurement_stages(measurements);
    if stages.is_empty() {
        return text("无 HSV 测量数据").into();
    }

    let mut table = column![row![
        text("阶段").width(Length::FillPortion(3)),
        text("参数").width(Length::FillPortion(1)),
        text("值").width(Length::FillPortion(3)),
    ]]
    .spacing(4);
    for stage in stages {
        let h = float_field(measurements, stage, "mean_h_deg");
        let s = float_field(measurements, stage, "mean_s");
        let v = float_field(measurements, stage, "mean_v");
        let value = match (h, s, v) {
            (Some(h), Some(s), Some(v)) => format!("({h:.2}, {s:.4}, {v:.4})"),
            _ => "数据不完整".into(),
        };
        table = table.push(row![
            text(stage.as_str()).width(Length::FillPortion(3)),
            text("HSV").width(Length::FillPortion(1)),
            text(value).width(Length::FillPortion(3)),
        ]);
    }
    table.into()
}

fn other_measurements<'a>(measurements: &'a [Measurement]) -> Element<'a, Message> {
    let mut table = column![row![
        text("阶段").width(Length::FillPortion(3)),
        text("字段").width(Length::FillPortion(3)),
        text("值").width(Length::FillPortion(2)),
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
            text(measurement.stage_id.as_str()).width(Length::FillPortion(3)),
            text(measurement.field_id.as_str()).width(Length::FillPortion(3)),
            text(format_measurement(measurement)).width(Length::FillPortion(2)),
        ]);
    }
    if count == 0 {
        text("无其他测量数据").into()
    } else {
        table.into()
    }
}

fn measurement_stages(measurements: &[Measurement]) -> Vec<&StageId> {
    let mut stages = Vec::new();
    for measurement in measurements {
        if !stages.contains(&&measurement.stage_id) {
            stages.push(&measurement.stage_id);
        }
    }
    stages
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
