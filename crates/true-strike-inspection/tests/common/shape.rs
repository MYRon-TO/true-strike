use true_strike_domain::{
    frame::{Frame, Rgb8Image},
    id::{ChannelId, FrameIdGenerator, OperatorId, SchemeId, StageId},
    time::UtcTimestamp,
};
use true_strike_inspection::config::{
    ChannelConfig, DecisionRule, FiniteF64, InspectionSchemeConfig, ParameterValue, StageConfig,
};

pub fn shape_frame(width: u32, height: u32, blank: bool) -> Frame {
    shape_frame_with_ids(width, height, blank, &FrameIdGenerator::new())
}

pub fn shape_frame_with_ids(width: u32, height: u32, blank: bool, ids: &FrameIdGenerator) -> Frame {
    let mut pixels = vec![0; width as usize * height as usize * 3];
    if !blank {
        for y in 200..500_u32.min(height) {
            for x in 400..800_u32.min(width) {
                let offset = (y as usize * width as usize + x as usize) * 3;
                pixels[offset..offset + 3].fill(255);
            }
        }
    }
    Frame::new(
        ids.next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

pub fn shape_config(rule: DecisionRule) -> InspectionSchemeConfig {
    use true_strike_inspection::operators::color_mean_match::NormalizedRoi;
    use true_strike_vision::preprocess::{
        EdgeThresholds, ExtractionOutcome, extract_shape_template,
    };

    let standard = shape_frame(1280, 720, false);
    let ExtractionOutcome::Completed(template) = extract_shape_template(
        &standard,
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        EdgeThresholds::default(),
        None,
    ) else {
        panic!("deterministic shape template must extract")
    };
    let template =
        true_strike_inspection::operators::shape_template_match::encode_template_parameter(
            &template.template,
        )
        .unwrap();
    let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("shape_core").unwrap(),
        revision: 1,
        name: "Shape core".into(),
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![StageConfig {
                stage_id: StageId::new("shape").unwrap(),
                display_name: "Shape".into(),
                operator_id: OperatorId::new("shape_template_match").unwrap(),
                enabled: true,
                parameters: ParameterValue::Object(vec![
                    (
                        "search_roi".into(),
                        ParameterValue::Object(vec![
                            ("x".into(), f(0.0)),
                            ("y".into(), f(0.0)),
                            ("width".into(), f(1.0)),
                            ("height".into(), f(1.0)),
                        ]),
                    ),
                    ("template".into(), template),
                    ("low_threshold".into(), ParameterValue::Int64(112)),
                    ("high_threshold".into(), ParameterValue::Int64(224)),
                    ("maximum_translation_x_px".into(), ParameterValue::Int64(15)),
                    ("maximum_translation_y_px".into(), ParameterValue::Int64(15)),
                    ("maximum_rotation_deg".into(), f(5.0)),
                    ("maximum_match_distance".into(), f(3.0)),
                    ("minimum_edge_coverage".into(), f(0.77)),
                    ("maximum_missing_ratio".into(), f(0.23)),
                ]),
            }],
        }],
        decision_rule: rule,
    }
}
