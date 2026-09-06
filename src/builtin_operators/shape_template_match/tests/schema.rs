use super::super::*;
use crate::domain::id::{OperatorId, ParameterFieldId};
use crate::scheme::error::{ParameterPath, ParameterPathSegment};
use crate::scheme::registry::{ParameterSchema, ParameterValidationError, validate_parameters};
use crate::scheme::{FiniteF64, ParameterValue};
use crate::shape::template::{EdgePoint, ShapeTemplate};
use crate::shape::{matching, preprocess};

fn f(value: f64) -> ParameterValue {
    ParameterValue::Float64(FiniteF64::new(value).unwrap())
}

fn object(values: &[(&str, ParameterValue)]) -> ParameterValue {
    ParameterValue::Object(
        values
            .iter()
            .map(|(name, value)| ((*name).into(), value.clone()))
            .collect(),
    )
}

fn valid_template() -> ParameterValue {
    let points = (0..32).map(|x| EdgePoint { x, y: 0 }).collect::<Vec<_>>();
    super::super::encode_template_parameter(&ShapeTemplate::new(1280, 720, points).unwrap())
        .unwrap()
}

fn valid() -> ParameterValue {
    object(&[
        (
            "search_roi",
            object(&[
                ("x", f(0.0)),
                ("y", f(0.0)),
                ("width", f(1.0)),
                ("height", f(1.0)),
            ]),
        ),
        ("template", valid_template()),
        ("low_threshold", ParameterValue::Int64(112)),
        ("high_threshold", ParameterValue::Int64(224)),
        ("maximum_translation_x_px", ParameterValue::Int64(15)),
        ("maximum_translation_y_px", ParameterValue::Int64(15)),
        ("maximum_rotation_deg", f(5.0)),
        ("maximum_match_distance", f(3.0)),
        ("minimum_edge_coverage", f(0.77)),
        ("maximum_missing_ratio", f(0.23)),
    ])
}

fn validate(value: &ParameterValue) -> Result<(), ParameterValidationError> {
    validate_parameters(
        &OperatorId::new(OPERATOR_ID).unwrap(),
        &parameter_contract(),
        value,
    )
}

fn field_path(parts: &[&str]) -> ParameterPath {
    parts.iter().fold(ParameterPath::root(), |path, part| {
        path.with(ParameterPathSegment::Field(
            ParameterFieldId::new(*part).unwrap(),
        ))
    })
}

fn assert_error(value: &ParameterValue, code: &str, path: &[&str]) {
    let error = validate(value).unwrap_err();
    assert_eq!(
        error.code,
        format!("operator.{OPERATOR_ID}.parameter.{code}")
    );
    assert_eq!(error.path, field_path(path));
}

fn members_mut<'a>(
    value: &'a mut ParameterValue,
    path: &[&str],
) -> &'a mut Vec<(String, ParameterValue)> {
    let mut current = value;
    for part in path {
        let ParameterValue::Object(members) = current else {
            panic!("path must contain objects")
        };
        current = &mut members.iter_mut().find(|(name, _)| name == part).unwrap().1;
    }
    let ParameterValue::Object(members) = current else {
        panic!("target must be object")
    };
    members
}

fn replace(value: &mut ParameterValue, path: &[&str], replacement: ParameterValue) {
    let (name, parents) = path.split_last().unwrap();
    let members = members_mut(value, parents);
    members.iter_mut().find(|(key, _)| key == name).unwrap().1 = replacement;
}

#[test]
fn schema_has_frozen_field_order_and_production_limits() {
    let contract = parameter_contract();
    let ParameterSchema::Object { fields } = contract.schema else {
        panic!("root schema must be Object")
    };
    assert_eq!(
        fields
            .iter()
            .map(|field| field.field_id.as_str())
            .collect::<Vec<_>>(),
        contracts::FIELD_IDS
    );
    assert_eq!(preprocess::RECOMMENDED_LOW_THRESHOLD, 112);
    assert_eq!(preprocess::RECOMMENDED_HIGH_THRESHOLD, 224);
    let defaults = matching::MatchParameters::default();
    assert_eq!(
        defaults.maximum_translation_x_px as i64,
        RECOMMENDED_MAXIMUM_TRANSLATION_X_PX
    );
    assert_eq!(
        defaults.maximum_translation_y_px as i64,
        RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX
    );
    assert_eq!(
        defaults.maximum_rotation_deg,
        RECOMMENDED_MAXIMUM_ROTATION_DEG
    );
    assert_eq!(
        defaults.maximum_match_distance,
        RECOMMENDED_MAXIMUM_MATCH_DISTANCE
    );
    assert_eq!(
        defaults.minimum_edge_coverage,
        RECOMMENDED_MINIMUM_EDGE_COVERAGE
    );
    assert_eq!(
        defaults.maximum_missing_ratio,
        RECOMMENDED_MAXIMUM_MISSING_RATIO
    );
}

#[test]
fn root_missing_unknown_and_top_level_types_have_stable_codes_and_paths() {
    assert_error(&ParameterValue::Bool(false), "invalid_parameters", &[]);
    let mut unknown = valid();
    members_mut(&mut unknown, &[]).push(("extra".into(), ParameterValue::Bool(false)));
    assert_error(&unknown, "unknown_field", &[]);

    for field in contracts::FIELD_IDS {
        let mut missing = valid();
        members_mut(&mut missing, &[]).retain(|(name, _)| name != field);
        assert_error(&missing, &format!("invalid_{field}"), &[field]);

        let mut wrong = valid();
        replace(&mut wrong, &[field], ParameterValue::Bool(false));
        assert_error(&wrong, &format!("invalid_{field}"), &[field]);
    }
}

#[test]
fn roi_and_template_object_shapes_map_to_their_top_level_errors() {
    for field in ["x", "y", "width", "height"] {
        let mut missing = valid();
        members_mut(&mut missing, &["search_roi"]).retain(|(name, _)| name != field);
        assert_error(&missing, "invalid_search_roi", &["search_roi", field]);

        let mut wrong = valid();
        replace(&mut wrong, &["search_roi", field], ParameterValue::Int64(0));
        assert_error(&wrong, "invalid_search_roi", &["search_roi", field]);
    }
    let mut roi_unknown = valid();
    members_mut(&mut roi_unknown, &["search_roi"])
        .push(("extra".into(), ParameterValue::Bool(false)));
    assert_error(&roi_unknown, "invalid_search_roi", &["search_roi"]);

    for field in [
        "template_format_version",
        "canonical_width",
        "canonical_height",
        "coordinate_system",
        "element_count",
        "point_data_base64",
        "integrity_crc32",
    ] {
        let mut missing = valid();
        members_mut(&mut missing, &["template"]).retain(|(name, _)| name != field);
        assert_error(&missing, "invalid_template", &["template", field]);

        let mut wrong = valid();
        replace(
            &mut wrong,
            &["template", field],
            ParameterValue::Bool(false),
        );
        assert_error(&wrong, "invalid_template", &["template", field]);
    }
    let mut template_unknown = valid();
    members_mut(&mut template_unknown, &["template"])
        .push(("extra".into(), ParameterValue::Bool(false)));
    assert_error(&template_unknown, "invalid_template", &["template"]);
}

#[test]
fn numeric_types_do_not_convert_and_each_top_level_bound_is_inclusive() {
    let integer_fields = [
        (
            "low_threshold",
            0,
            i64::from(preprocess::MAX_GRADIENT_THRESHOLD),
        ),
        (
            "high_threshold",
            0,
            i64::from(preprocess::MAX_GRADIENT_THRESHOLD),
        ),
        (
            "maximum_translation_x_px",
            0,
            i64::from(matching::MAX_TRANSLATION_PX),
        ),
        (
            "maximum_translation_y_px",
            0,
            i64::from(matching::MAX_TRANSLATION_PX),
        ),
    ];
    for (field, minimum, maximum) in integer_fields {
        let relation_valid_minimum = if matches!(field, "low_threshold" | "high_threshold") {
            1
        } else {
            minimum
        };
        for accepted in [relation_valid_minimum, maximum] {
            let mut value = valid();
            replace(&mut value, &[field], ParameterValue::Int64(accepted));
            if field == "low_threshold" {
                replace(
                    &mut value,
                    &["high_threshold"],
                    ParameterValue::Int64(maximum),
                );
            } else if field == "high_threshold" {
                replace(&mut value, &["low_threshold"], ParameterValue::Int64(1));
            }
            validate(&value).unwrap();
        }
        for rejected in [minimum - 1, maximum + 1] {
            let mut value = valid();
            replace(&mut value, &[field], ParameterValue::Int64(rejected));
            assert_error(&value, &format!("invalid_{field}"), &[field]);
        }
        let mut wrong = valid();
        replace(&mut wrong, &[field], f(minimum as f64));
        assert_error(&wrong, &format!("invalid_{field}"), &[field]);
    }

    let float_fields = [
        ("maximum_rotation_deg", matching::MAX_ROTATION_DEG),
        ("maximum_match_distance", matching::MAX_MATCH_DISTANCE_PX),
        ("minimum_edge_coverage", matching::MAX_COVERAGE_RATIO),
        ("maximum_missing_ratio", matching::MAX_COVERAGE_RATIO),
    ];
    for (field, maximum) in float_fields {
        for accepted in [0.0, maximum] {
            let mut value = valid();
            replace(&mut value, &[field], f(accepted));
            validate(&value).unwrap();
        }
        for rejected in [-f64::EPSILON, maximum + 1.0e-6] {
            let mut value = valid();
            replace(&mut value, &[field], f(rejected));
            assert_error(&value, &format!("invalid_{field}"), &[field]);
        }
        let mut wrong = valid();
        replace(&mut wrong, &[field], ParameterValue::Int64(0));
        assert_error(&wrong, &format!("invalid_{field}"), &[field]);
    }
    assert!(FiniteF64::new(f64::NAN).is_none());
    assert!(FiniteF64::new(f64::INFINITY).is_none());
}

#[test]
fn template_schema_does_not_convert_primitive_types() {
    for field in [
        "template_format_version",
        "canonical_width",
        "canonical_height",
        "element_count",
    ] {
        let mut parameters = valid();
        replace(&mut parameters, &["template", field], f(1.0));
        assert_error(&parameters, "invalid_template", &["template", field]);
    }

    for field in ["coordinate_system", "point_data_base64", "integrity_crc32"] {
        let mut parameters = valid();
        replace(
            &mut parameters,
            &["template", field],
            ParameterValue::Int64(1),
        );
        assert_error(&parameters, "invalid_template", &["template", field]);
    }
}

#[test]
fn declaration_order_determines_first_error() {
    let mut value = valid();
    members_mut(&mut value, &[]).retain(|(name, _)| name != "search_roi" && name != "template");
    assert_error(&value, "invalid_search_roi", &["search_roi"]);
}
