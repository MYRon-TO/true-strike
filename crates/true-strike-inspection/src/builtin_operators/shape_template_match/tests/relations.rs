use super::super::*;

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::config::model::{DecisionRule, DraftMutation, InspectionSchemeConfig, StageConfig};
use crate::config::{FiniteF64, ParameterValue, apply_draft_mutation};
use crate::descriptor::{
    OperatorConfigDescriptor, OperatorConfigRegistry, StageOutputType, validate_parameters,
};
use crate::domain::id::{OperatorId, SchemeId, StageId};
use crate::shape::codec::TemplateCodecError;
use crate::shape::template::{EdgePoint, ShapeTemplate, TemplateError};

fn f(value: f64) -> ParameterValue {
    ParameterValue::Float64(FiniteF64::new(value).unwrap())
}

fn points(count: usize, width: u16) -> Vec<EdgePoint> {
    (0..count)
        .map(|index| EdgePoint {
            x: (index % usize::from(width)) as u16,
            y: (index / usize::from(width)) as u16,
        })
        .collect()
}

/// Builds integrity-correct malformed wire fixtures so semantic error ordering remains tested.
fn fixture_integrity(width: u16, height: u16, points: &[EdgePoint]) -> u32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(b"TSST");
    crc.update(&1_u16.to_le_bytes());
    crc.update(&width.to_le_bytes());
    crc.update(&height.to_le_bytes());
    crc.update(b"roi_pixel_top_left_v1");
    crc.update(&(points.len() as u32).to_le_bytes());
    for point in points {
        crc.update(&point.x.to_le_bytes());
        crc.update(&point.y.to_le_bytes());
    }
    crc.finalize()
}

fn encoded_template(width: u16, height: u16, count: usize) -> ParameterValue {
    super::super::encode_template_parameter(
        &ShapeTemplate::new(width, height, points(count, width)).unwrap(),
    )
    .unwrap()
}

fn valid() -> ParameterValue {
    ParameterValue::Object(vec![
        (
            "search_roi".into(),
            ParameterValue::Object(vec![
                ("x".into(), f(0.0)),
                ("y".into(), f(0.0)),
                ("width".into(), f(1.0)),
                ("height".into(), f(1.0)),
            ]),
        ),
        ("template".into(), encoded_template(1280, 720, 32)),
        ("low_threshold".into(), ParameterValue::Int64(112)),
        ("high_threshold".into(), ParameterValue::Int64(224)),
        ("maximum_translation_x_px".into(), ParameterValue::Int64(15)),
        ("maximum_translation_y_px".into(), ParameterValue::Int64(15)),
        ("maximum_rotation_deg".into(), f(5.0)),
        ("maximum_match_distance".into(), f(3.0)),
        ("minimum_edge_coverage".into(), f(0.77)),
        ("maximum_missing_ratio".into(), f(0.23)),
    ])
}

fn object_mut<'a>(
    value: &'a mut ParameterValue,
    field: &str,
) -> &'a mut Vec<(String, ParameterValue)> {
    let ParameterValue::Object(root) = value else {
        panic!()
    };
    let ParameterValue::Object(object) =
        &mut root.iter_mut().find(|(name, _)| name == field).unwrap().1
    else {
        panic!()
    };
    object
}

fn set(value: &mut ParameterValue, field: &str, replacement: ParameterValue) {
    let ParameterValue::Object(root) = value else {
        panic!()
    };
    root.iter_mut().find(|(name, _)| name == field).unwrap().1 = replacement;
}

fn set_nested(value: &mut ParameterValue, object: &str, field: &str, replacement: ParameterValue) {
    object_mut(value, object)
        .iter_mut()
        .find(|(name, _)| name == field)
        .unwrap()
        .1 = replacement;
}

fn validate(value: &ParameterValue) -> Result<(), ParameterValidationError> {
    validate_parameters(
        &OperatorId::new(OPERATOR_ID).unwrap(),
        &parameter_contract(),
        value,
    )
}

fn assert_code(value: &ParameterValue, suffix: &str) -> ParameterValidationError {
    let error = validate(value).unwrap_err();
    assert_eq!(
        error.code,
        format!("operator.{OPERATOR_ID}.parameter.{suffix}")
    );
    error
}

fn template_reason(value: &ParameterValue) -> TemplateCodecError {
    match parse_strict(value).unwrap_err() {
        StrictParameterError::Template(reason) => reason,
        other => panic!("expected structured template reason, got {other:?}"),
    }
}

fn template_field_mut(value: &mut ParameterValue, index: usize) -> &mut ParameterValue {
    let ParameterValue::Object(root) = value else {
        panic!()
    };
    let ParameterValue::Object(fields) = &mut root
        .iter_mut()
        .find(|(name, _)| name == "template")
        .unwrap()
        .1
    else {
        panic!()
    };
    &mut fields[index].1
}

fn reseal_raw(value: &mut ParameterValue, raw: &[u8], count: usize) {
    *template_field_mut(value, 4) = ParameterValue::Int64(count as i64);
    *template_field_mut(value, 5) = ParameterValue::String(STANDARD.encode(raw));
    let decoded = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| EdgePoint {
            x: u16::from_le_bytes([bytes[0], bytes[1]]),
            y: u16::from_le_bytes([bytes[2], bytes[3]]),
        })
        .collect::<Vec<_>>();
    *template_field_mut(value, 6) =
        ParameterValue::String(format!("{:08x}", fixture_integrity(1280, 720, &decoded)));
}

#[test]
fn threshold_checks_are_first_and_stably_ordered() {
    let mut value = valid();
    set(&mut value, "low_threshold", ParameterValue::Int64(0));
    set(&mut value, "high_threshold", ParameterValue::Int64(0));
    *template_field_mut(&mut value, 0) = ParameterValue::Int64(2);
    assert_code(&value, "invalid_low_threshold");

    set(&mut value, "low_threshold", ParameterValue::Int64(2));
    set(&mut value, "high_threshold", ParameterValue::Int64(1));
    assert_code(&value, "threshold_order");
}

#[test]
fn roi_semantics_rasterization_and_deployment_bounds_are_checked() {
    for (field, replacement) in [
        ("x", f(-0.1)),
        ("y", f(1.0)),
        ("width", f(0.0)),
        ("height", f(-0.1)),
    ] {
        let mut value = valid();
        set_nested(&mut value, "search_roi", field, replacement);
        assert_code(&value, "invalid_search_roi");
    }

    let mut outside = valid();
    set_nested(&mut outside, "search_roi", "x", f(0.9));
    set_nested(&mut outside, "search_roi", "width", f(0.2));
    assert_code(&outside, "invalid_search_roi");

    let mut unrepresentable = valid();
    set_nested(&mut unrepresentable, "search_roi", "x", f(0.5));
    set_nested(
        &mut unrepresentable,
        "search_roi",
        "width",
        f(f64::MIN_POSITIVE),
    );
    assert_code(&unrepresentable, "invalid_search_roi");

    validate(&valid()).unwrap();
    let parsed = parse_validated_search_roi(&valid());
    assert_eq!(parsed.width, 1.0);
    assert_eq!(parsed.height, 1.0);
}

#[test]
fn roi_raster_dimensions_must_match_decoded_template() {
    let mut value = valid();
    set(&mut value, "template", encoded_template(1279, 720, 32));
    assert_code(&value, "dimension_mismatch");
}

#[test]
fn template_parameter_adapter_owns_shape_and_type_errors() {
    assert_eq!(
        super::super::decode_template_parameter(&ParameterValue::Null),
        Err(TemplateCodecError::NotObject)
    );
    let template = encoded_template(1280, 720, 32);
    let mut layout = template.clone();
    let ParameterValue::Object(fields) = &mut layout else {
        panic!()
    };
    fields.swap(0, 1);
    assert_eq!(
        super::super::decode_template_parameter(&layout),
        Err(TemplateCodecError::WrongFieldLayout)
    );
    let mut wrong_type = template;
    let ParameterValue::Object(fields) = &mut wrong_type else {
        panic!()
    };
    fields[0].1 = ParameterValue::String("1".into());
    assert_eq!(
        super::super::decode_template_parameter(&wrong_type),
        Err(TemplateCodecError::WrongFieldType)
    );
}

#[test]
fn oversized_template_parameter_is_borrowed_until_codec_rejection() {
    let mut template = encoded_template(1280, 720, 32);
    let ParameterValue::Object(fields) = &mut template else {
        panic!()
    };
    fields[5].1 =
        ParameterValue::String("A".repeat(crate::shape::codec::MAX_POINT_DATA_BASE64_LEN + 1));
    let ParameterValue::String(source) = &fields[5].1 else {
        panic!()
    };
    let source_ptr = source.as_ptr();
    let borrowed = super::super::borrow_template_parameter(&template).unwrap();
    assert!(matches!(
        borrowed.point_data_base64,
        std::borrow::Cow::Borrowed(_)
    ));
    assert_eq!(borrowed.point_data_base64.as_ptr(), source_ptr);
    assert_eq!(
        crate::shape::codec::decode(&borrowed),
        Err(TemplateCodecError::Base64TextTooLong)
    );
}
#[test]
fn template_codec_failures_share_external_code_and_keep_structured_reason() {
    let mut cases = Vec::new();

    let mut layout = valid();
    object_mut(&mut layout, "template").swap(0, 1);
    cases.push((layout, TemplateCodecError::WrongFieldLayout));

    let mut version = valid();
    *template_field_mut(&mut version, 0) = ParameterValue::Int64(2);
    cases.push((version, TemplateCodecError::UnknownVersion));

    let mut base64 = valid();
    let ParameterValue::String(text) = template_field_mut(&mut base64, 5) else {
        panic!()
    };
    text.replace_range(0..1, "!");
    cases.push((base64, TemplateCodecError::InvalidBase64));

    let mut length = valid();
    *template_field_mut(&mut length, 4) = ParameterValue::Int64(33);
    cases.push((length, TemplateCodecError::PointDataLengthMismatch));

    let mut crc_text = valid();
    *template_field_mut(&mut crc_text, 6) = ParameterValue::String("ABCDEF00".into());
    cases.push((crc_text, TemplateCodecError::InvalidCrcText));

    let mut crc = valid();
    *template_field_mut(&mut crc, 6) = ParameterValue::String("00000000".into());
    cases.push((crc, TemplateCodecError::IntegrityMismatch));

    for (value, reason) in cases {
        assert_eq!(template_reason(&value), reason);
        let error = assert_code(&value, "invalid_template");
        assert_eq!(error.diagnostic, format!("TemplateCodecError::{reason:?}"));
    }
}

#[test]
fn template_count_order_duplicate_coordinate_and_degenerate_reasons_are_preserved() {
    for (points, reason) in [
        (
            {
                let mut p = points(32, 1280);
                p.swap(0, 1);
                p
            },
            TemplateError::PointsNotStrictlyOrdered,
        ),
        (
            {
                let mut p = points(32, 1280);
                p[1] = p[0];
                p
            },
            TemplateError::PointsNotStrictlyOrdered,
        ),
        (
            {
                let mut p = points(32, 1280);
                p[31].x = 1280;
                p
            },
            TemplateError::PointOutOfBounds,
        ),
        (points(31, 1280), TemplateError::TooFewEdgePoints),
    ] {
        let raw = points
            .iter()
            .flat_map(|point| {
                point
                    .x
                    .to_le_bytes()
                    .into_iter()
                    .chain(point.y.to_le_bytes())
            })
            .collect::<Vec<_>>();
        let mut value = valid();
        reseal_raw(&mut value, &raw, points.len());
        let expected = TemplateCodecError::InvalidTemplate(reason);
        assert_eq!(template_reason(&value), expected);
        assert_code(&value, "invalid_template");
    }
}

#[test]
fn maximum_template_builds_immutably_and_oversized_declarations_fail_bounded() {
    let mut maximum = valid();
    set(
        &mut maximum,
        "template",
        encoded_template(1280, 720, MAX_EDGE_POINTS),
    );
    validate(&maximum).unwrap();
    let typed = parse_strict(&maximum).unwrap();
    let executable = build(&maximum);
    assert_eq!(typed.template, executable.parameters.template);
    assert_eq!(typed.template.element_count(), MAX_EDGE_POINTS as u32);
    assert_eq!(typed.template.canonical_width(), 1280);
    assert_eq!(typed.template.canonical_height(), 720);

    let mut oversized_count = valid();
    *template_field_mut(&mut oversized_count, 4) = ParameterValue::Int64(8193);
    *template_field_mut(&mut oversized_count, 5) =
        ParameterValue::String("A".repeat(MAX_POINT_DATA_BASE64_LEN + 1));
    assert_eq!(
        template_reason(&oversized_count),
        TemplateCodecError::ElementCountExceeded
    );
    assert_code(&oversized_count, "invalid_template");

    let mut oversized_text = valid();
    *template_field_mut(&mut oversized_text, 5) =
        ParameterValue::String("A".repeat(MAX_POINT_DATA_BASE64_LEN + 1));
    assert_eq!(
        template_reason(&oversized_text),
        TemplateCodecError::Base64TextTooLong
    );
    assert_code(&oversized_text, "invalid_template");
}

#[test]
#[should_panic(expected = "validated shape parameters failed strict parse")]
fn build_panics_when_parameters_violate_contract() {
    let mut invalid = valid();
    set(&mut invalid, "low_threshold", ParameterValue::Int64(0));

    let _ = build(&invalid);
}

struct Registry(OperatorConfigDescriptor);
impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        (&self.0.operator_id == id).then_some(&self.0)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(std::iter::once(&self.0))
    }
}

#[test]
fn mutation_and_complete_config_validation_use_the_same_parameter_contract() {
    let operator_id = OperatorId::new(OPERATOR_ID).unwrap();
    let registry = Registry(OperatorConfigDescriptor {
        operator_id: operator_id.clone(),
        editor_display_name: "Shape".into(),
        editor_capability: None,
        authoring_capability: None,
        parameter_contract: parameter_contract(),
        stage_output_type: StageOutputType(STAGE_OUTPUT_TYPE.into()),
        stage_output_fields: vec![],
        decision_fields: vec![],
    });
    let stage_id = StageId::new("shape").unwrap();
    let config = InspectionSchemeConfig {
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 0,
        name: "shape".into(),
        channels: vec![crate::config::ChannelConfig {
            channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![StageConfig {
                stage_id: stage_id.clone(),
                display_name: "Shape".into(),
                operator_id,
                enabled: true,
                parameters: valid(),
            }],
        }],
        decision_rule: DecisionRule::AlwaysPass,
    };
    let mut invalid = valid();
    set(&mut invalid, "low_threshold", ParameterValue::Int64(0));
    let direct = assert_code(&invalid, "invalid_low_threshold");
    let mutation = apply_draft_mutation(
        &config,
        DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters: invalid,
        },
        &registry,
    )
    .unwrap_err();
    let crate::config::error::AppCommandError::ConfigInvalid { code, .. } = mutation else {
        panic!("expected ConfigInvalid")
    };
    assert_eq!(code, direct.code);
}
