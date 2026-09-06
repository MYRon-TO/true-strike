//! Pure construction and editing of production shape-template-match parameters.

use std::borrow::Borrow;

use crate::domain::id::OperatorId;
use crate::scheme::operators::color_mean_match::NormalizedRoi;
use crate::scheme::registry::{ParameterValidationError, validate_parameters};
use crate::scheme::{FiniteF64, ParameterValue};
use crate::shape::codec::TemplateCodecError;
use crate::shape::matching::MatchParameters;
use crate::shape::preprocess::EdgeThresholds;
use crate::shape::template::ShapeTemplate;

use super::{OPERATOR_ID, ShapeTemplateMatchParameters, parameter_contract, parse_strict};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthoringValues {
    pub search_roi: NormalizedRoi,
    pub thresholds: EdgeThresholds,
    pub match_parameters: MatchParameters,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthoringError {
    Template(TemplateCodecError),
    Validation(ParameterValidationError),
    NonFinite(&'static str),
}

pub fn build_new_parameters(
    template: impl Borrow<ShapeTemplate>,
    values: AuthoringValues,
) -> Result<ParameterValue, AuthoringError> {
    serialize(template.borrow(), values)
}

pub fn edit_parameters(
    current: &ParameterValue,
    values: AuthoringValues,
) -> Result<ParameterValue, AuthoringError> {
    let current = parse_authoring_parameters(current)?;
    serialize(&current.template, values)
}

pub fn replace_extracted_template(
    current: &ParameterValue,
    search_roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    template: impl Borrow<ShapeTemplate>,
) -> Result<ParameterValue, AuthoringError> {
    let current = parse_authoring_parameters(current)?;
    serialize(
        template.borrow(),
        AuthoringValues {
            search_roi,
            thresholds,
            match_parameters: current.match_parameters,
        },
    )
}

pub fn parse_authoring_parameters(
    parameters: &ParameterValue,
) -> Result<ShapeTemplateMatchParameters, AuthoringError> {
    validate(parameters)?;
    match parse_strict(parameters) {
        Ok(value) => Ok(value),
        Err(super::StrictParameterError::Validation(error)) => {
            Err(AuthoringError::Validation(error))
        }
        Err(super::StrictParameterError::Template(error)) => Err(AuthoringError::Template(error)),
    }
}

fn serialize(
    template: &ShapeTemplate,
    values: AuthoringValues,
) -> Result<ParameterValue, AuthoringError> {
    let float = |value: f64, field| {
        FiniteF64::new(value)
            .map(ParameterValue::Float64)
            .ok_or(AuthoringError::NonFinite(field))
    };
    let roi = values.search_roi;
    let matches = values.match_parameters;
    let parameters = ParameterValue::Object(vec![
        (
            "search_roi".into(),
            ParameterValue::Object(vec![
                ("x".into(), float(roi.x, "search_roi.x")?),
                ("y".into(), float(roi.y, "search_roi.y")?),
                ("width".into(), float(roi.width, "search_roi.width")?),
                ("height".into(), float(roi.height, "search_roi.height")?),
            ]),
        ),
        (
            "template".into(),
            super::encode_template_parameter(template).map_err(AuthoringError::Template)?,
        ),
        (
            "low_threshold".into(),
            ParameterValue::Int64(i64::from(values.thresholds.low)),
        ),
        (
            "high_threshold".into(),
            ParameterValue::Int64(i64::from(values.thresholds.high)),
        ),
        (
            "maximum_translation_x_px".into(),
            ParameterValue::Int64(i64::from(matches.maximum_translation_x_px)),
        ),
        (
            "maximum_translation_y_px".into(),
            ParameterValue::Int64(i64::from(matches.maximum_translation_y_px)),
        ),
        (
            "maximum_rotation_deg".into(),
            float(matches.maximum_rotation_deg, "maximum_rotation_deg")?,
        ),
        (
            "maximum_match_distance".into(),
            float(matches.maximum_match_distance, "maximum_match_distance")?,
        ),
        (
            "minimum_edge_coverage".into(),
            float(matches.minimum_edge_coverage, "minimum_edge_coverage")?,
        ),
        (
            "maximum_missing_ratio".into(),
            float(matches.maximum_missing_ratio, "maximum_missing_ratio")?,
        ),
    ]);
    validate(&parameters)?;
    Ok(parameters)
}

fn validate(parameters: &ParameterValue) -> Result<(), AuthoringError> {
    validate_parameters(
        &OperatorId::new(OPERATOR_ID).expect("static operator id"),
        &parameter_contract(),
        parameters,
    )
    .map_err(AuthoringError::Validation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::template::EdgePoint;

    fn template(y: u16) -> ShapeTemplate {
        ShapeTemplate::new(1280, 720, (0..32).map(|x| EdgePoint { x, y }).collect()).unwrap()
    }

    fn values() -> AuthoringValues {
        AuthoringValues {
            search_roi: NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            thresholds: EdgeThresholds {
                low: 112,
                high: 224,
            },
            match_parameters: MatchParameters::default(),
        }
    }

    #[test]
    fn new_parameters_have_production_order_and_build() {
        let parameters = build_new_parameters(template(0), values()).unwrap();
        let ParameterValue::Object(fields) = &parameters else {
            panic!()
        };
        assert_eq!(
            fields
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            super::super::contracts::FIELD_IDS
        );
        super::super::build(&parameters);
    }

    #[test]
    fn ordinary_edit_preserves_decoded_template() {
        let original = build_new_parameters(template(0), values()).unwrap();
        let mut changed = values();
        changed.thresholds = EdgeThresholds {
            low: 100,
            high: 200,
        };
        changed.match_parameters.maximum_rotation_deg = 7.0;
        let edited = edit_parameters(&original, changed).unwrap();
        assert_eq!(
            parse_authoring_parameters(&edited).unwrap().template,
            parse_authoring_parameters(&original).unwrap().template
        );
    }

    #[test]
    fn reextraction_preserves_all_six_match_values() {
        let original = build_new_parameters(template(0), values()).unwrap();
        let replaced = replace_extracted_template(
            &original,
            values().search_roi,
            EdgeThresholds { low: 90, high: 180 },
            template(1),
        )
        .unwrap();
        let before = parse_authoring_parameters(&original).unwrap();
        let after = parse_authoring_parameters(&replaced).unwrap();
        assert_eq!(after.match_parameters, before.match_parameters);
        assert_ne!(after.template, before.template);
        assert_eq!(after.thresholds, EdgeThresholds { low: 90, high: 180 });
    }

    #[test]
    fn invalid_typed_input_is_structured() {
        let mut invalid = values();
        invalid.match_parameters.maximum_rotation_deg = f64::NAN;
        assert_eq!(
            build_new_parameters(template(0), invalid),
            Err(AuthoringError::NonFinite("maximum_rotation_deg"))
        );
    }
}
