//! Stage rows use only the pinned inspection, never the current editor parameters.
use super::*;
use crate::inspection::result::{
    Measurement, MeasurementUnit, MeasurementValue, OrderedStageOutput, StageOutputValue,
};
use iced::widget::column;

pub(super) const COLOR: &[&str] = &[
    "mean_h_deg",
    "mean_s",
    "mean_v",
    "delta_h_deg",
    "delta_s",
    "delta_v",
    "mean_r",
    "mean_g",
    "mean_b",
    "pixel_count",
];
pub(super) const SHAPE: &[&str] = &[
    "score",
    "edge_coverage",
    "missing_ratio",
    "translation_x",
    "translation_y",
    "rotation_deg",
];

pub(super) fn label(id: &str) -> &str {
    match id {
        "matched" => "是否匹配",
        "score" => "匹配距离评分",
        "edge_coverage" => "边缘覆盖率",
        "missing_ratio" => "缺失率",
        "translation_x" => "X 平移",
        "translation_y" => "Y 平移",
        "rotation_deg" => "旋转角度",
        "mean_h_deg" => "色相均值",
        "mean_s" => "饱和度均值",
        "mean_v" => "明度均值",
        "delta_h_deg" => "色相偏差",
        "delta_s" => "饱和度偏差",
        "delta_v" => "明度偏差",
        "mean_r" => "红色均值",
        "mean_g" => "绿色均值",
        "mean_b" => "蓝色均值",
        "pixel_count" => "像素数",
        _ => id,
    }
}

pub(super) fn unit(id: &str) -> &'static str {
    match id {
        "mean_h_deg" | "delta_h_deg" | "rotation_deg" => "°",
        "translation_x" | "translation_y" | "pixel_count" => " px",
        _ => "",
    }
}

fn format_measurement(m: &Measurement) -> String {
    let value = match m.value {
        MeasurementValue::Int64(value) => value.to_string(),
        MeasurementValue::Float64(value) => format!("{:.4}", value.get()),
    };
    match m.unit {
        MeasurementUnit::Unitless => value,
        MeasurementUnit::Degrees => format!("{value}°"),
        MeasurementUnit::Pixels => format!("{value} px"),
    }
}

fn matched(stage: &OrderedStageOutput) -> &'static str {
    match stage
        .output
        .fields
        .iter()
        .find(|f| f.field_id.as_str() == "matched")
        .map(|f| &f.value)
    {
        Some(StageOutputValue::Bool(true)) => "匹配",
        Some(StageOutputValue::Bool(false)) => "不匹配",
        _ => "无匹配数据",
    }
}

// The built-ins publish the same field both as output and as a measurement.
// Prefer the measurement's declared unit, falling back to the output if absent.
fn fields<'a>(
    stage: &'a OrderedStageOutput,
    measurements: &'a [Measurement],
) -> Vec<(&'a str, String)> {
    let mut values: Vec<_> = measurements
        .iter()
        .filter(|m| m.stage_id == stage.stage_id)
        .map(|m| (m.field_id.as_str(), format_measurement(m)))
        .collect();
    for field in &stage.output.fields {
        let id = field.field_id.as_str();
        if id == "matched" || values.iter().any(|(name, _)| *name == id) {
            continue;
        }
        let value = match &field.value {
            StageOutputValue::Bool(v) => if *v { "是" } else { "否" }.to_owned(),
            StageOutputValue::Int64(v) => format!("{v}{}", unit(id)),
            StageOutputValue::Float64(v) => format!("{:.4}{}", v.get(), unit(id)),
            StageOutputValue::String(v) => v.clone(),
        };
        values.push((id, value));
    }
    values
}

fn details(stage: &OrderedStageOutput, output: &ChannelOutput) -> Element<'static, Message> {
    let mut values = fields(stage, &output.measurements);
    let mut body = column![].spacing(4);
    if values.is_empty() {
        body = body.push(style::muted("无其他输出与测量"));
    }
    let mut take = |id: &str| {
        values
            .iter()
            .position(|(name, _)| *name == id)
            .map(|i| values.remove(i).1)
    };
    let hsv = ["H", "S", "V"]
        .into_iter()
        .enumerate()
        .map(|(i, key)| (key, take(COLOR[i]), take(COLOR[i + 3])))
        .collect::<Vec<_>>();
    if hsv
        .iter()
        .any(|(_, mean, delta)| mean.is_some() || delta.is_some())
    {
        body = body.push(style::controls::table_row(
            "颜色",
            ["均值", "与目标偏差"],
            true,
        ));
        for (key, mean, delta) in hsv {
            body = body.push(style::controls::table_row(
                key,
                [
                    mean.unwrap_or_else(|| "缺失".into()),
                    delta.unwrap_or_else(|| "缺失".into()),
                ],
                false,
            ));
        }
    }
    for &id in SHAPE {
        if let Some(value) = take(id) {
            body = body.push(style::controls::table_row(label(id), [value], false));
        }
    }
    if !values.is_empty() {
        body = body.push(style::muted("其他输出与测量"));
    }
    for (id, value) in values {
        body = body.push(style::controls::table_row(label(id), [value], false));
    }
    let count = output
        .defects
        .iter()
        .filter(|d| d.stage_id == stage.stage_id)
        .count();
    body.push(style::muted(format!("缺陷：{count}"))).into()
}

pub(super) fn view(
    state: &Feedback,
    p: &InspectionPresentation,
    output: &ChannelOutput,
) -> Element<'static, Message> {
    if output.stage_outputs.is_empty() {
        return style::muted("无阶段输出").into();
    }
    let mut rows = column![].spacing(4);
    for stage in &output.stage_outputs {
        let id = p.metadata().inspection_id();
        let channel = &output.channel_id;
        let open = state
            .expanded
            .as_ref()
            .is_some_and(|(i, c, s)| *i == id && c == channel && s == &stage.stage_id);
        let name = stage_label(p, channel, &stage.stage_id);
        let arrow = if open { "▾" } else { "▸" };
        rows = rows.push(style::choice_action(
            format!("{arrow} {name} · {}", matched(stage)),
            Some(Message::Feedback(Action::Stage(
                id,
                channel.clone(),
                stage.stage_id.clone(),
            ))),
            open,
        ));
        if open {
            rows = rows.push(details(stage, output));
        }
    }
    rows.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::StageOutputFieldId;
    use crate::inspection::result::{StageOutput, StageOutputField, StageOutputType};
    use crate::scheme::model::FiniteF64;

    fn stage() -> OrderedStageOutput {
        OrderedStageOutput {
            stage_id: StageId::new("test").unwrap(),
            output: StageOutput {
                output_type: StageOutputType("test".into()),
                fields: vec![],
            },
        }
    }

    fn field(id: &str, value: StageOutputValue) -> StageOutputField {
        StageOutputField {
            field_id: StageOutputFieldId::new(id).unwrap(),
            value,
        }
    }

    #[test]
    fn shape_fields_are_unique_ordered_and_keep_declared_units() {
        let mut stage = stage();
        stage
            .output
            .fields
            .push(field("matched", StageOutputValue::Bool(false)));
        let mut measurements = vec![];
        for (&id, unit) in SHAPE.iter().zip([
            MeasurementUnit::Unitless,
            MeasurementUnit::Unitless,
            MeasurementUnit::Unitless,
            MeasurementUnit::Pixels,
            MeasurementUnit::Pixels,
            MeasurementUnit::Degrees,
        ]) {
            let v = FiniteF64::new(1.0).unwrap();
            stage
                .output
                .fields
                .push(field(id, StageOutputValue::Float64(v)));
            measurements.push(Measurement {
                stage_id: stage.stage_id.clone(),
                field_id: StageOutputFieldId::new(id).unwrap(),
                value: MeasurementValue::Float64(v),
                unit,
            });
        }
        assert_eq!(matched(&stage), "不匹配");
        let rows = fields(&stage, &measurements);
        assert_eq!(rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(), SHAPE);
        assert_eq!(
            rows.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>(),
            [
                "1.0000",
                "1.0000",
                "1.0000",
                "1.0000 px",
                "1.0000 px",
                "1.0000°"
            ]
        );
        assert_eq!(fields(&stage, &[]), rows);
    }

    #[test]
    fn partial_hsv_keeps_zero_and_never_borrows_another_stage() {
        let mut stage = stage();
        stage.output.fields = vec![
            field("matched", StageOutputValue::Bool(true)),
            field(
                "mean_h_deg",
                StageOutputValue::Float64(FiniteF64::new(0.0).unwrap()),
            ),
            field("pixel_count", StageOutputValue::Int64(17)),
            field("note", StageOutputValue::String("sample".into())),
        ];
        let other = Measurement {
            stage_id: StageId::new("other").unwrap(),
            field_id: StageOutputFieldId::new("delta_h_deg").unwrap(),
            value: MeasurementValue::Float64(FiniteF64::new(10.0).unwrap()),
            unit: MeasurementUnit::Degrees,
        };
        assert_eq!(matched(&stage), "匹配");
        assert_eq!(
            fields(&stage, &[other]),
            vec![
                ("mean_h_deg", "0.0000°".into()),
                ("pixel_count", "17 px".into()),
                ("note", "sample".into())
            ]
        );
    }
}
