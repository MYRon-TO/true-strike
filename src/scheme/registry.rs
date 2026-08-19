//! Read-only operator contracts used by configuration validation.

use crate::domain::id::{
    DecisionFieldId, OperatorId, ParameterFieldId, StageId, StageOutputFieldId,
};
use crate::inspection::artifact::{ArtifactKind, DerivedArtifactDescriptor};

use super::error::{ParameterPath, ParameterPathSegment};
use super::model::{ExpressionType, FiniteF64, ParameterValue};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputType(pub String);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatBound {
    pub value: FiniteF64,
    pub inclusive: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParameterSchema {
    Bool,
    Int64 {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    Float64 {
        minimum: Option<FloatBound>,
        maximum: Option<FloatBound>,
    },
    String {
        min_length: usize,
        max_length: usize,
    },
    Enum {
        variants: Vec<String>,
    },
    Object {
        fields: Vec<ParameterField>,
    },
    Array {
        item_schema: Box<ParameterSchema>,
        min_items: usize,
        max_items: usize,
    },
    StageOutputReference {
        expected_stage_output_type: StageOutputType,
        expected_field_type: ExpressionType,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParameterField {
    pub field_id: ParameterFieldId,
    pub required: bool,
    pub schema: ParameterSchema,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParameterValidationError {
    pub path: ParameterPath,
    pub code: String,
    pub diagnostic: String,
}

pub type ParameterValidationRule = fn(&ParameterValue) -> Result<(), ParameterValidationError>;

#[derive(Clone, Debug, PartialEq)]
pub struct ParameterContract {
    pub schema: ParameterSchema,
    pub validation_rules: Vec<ParameterValidationRule>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionFieldDescriptor {
    pub field_id: DecisionFieldId,
    pub output_field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputFieldDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OperatorConfigDescriptor {
    pub operator_id: OperatorId,
    pub parameter_contract: ParameterContract,
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParameterErrorDescriptor {
    pub code: String,
    pub path: ParameterPath,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameAccess {
    None,
    Required,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriorOutputInputDescriptor {
    pub input_id: String,
    pub expected_stage_output_type: StageOutputType,
    pub binding_parameter_path: ParameterPath,
    pub required: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArtifactType {
    Bool,
    Int64,
    Float64,
    String,
    Bytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedArtifactRequirement {
    pub artifact_kind: String,
    pub parameter_bindings: Vec<ParameterPath>,
    pub expected_type: ArtifactType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InputContract {
    pub frame_access: FrameAccess,
    pub prior_outputs: Vec<PriorOutputInputDescriptor>,
    pub derived_artifacts: Vec<DerivedArtifactRequirement>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeasurementDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
    pub unit: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefectDescriptor {
    pub defect_type: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VisualizationDescriptor {
    pub visualization_type: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputContract {
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
    pub measurements: Vec<MeasurementDescriptor>,
    pub defects: Vec<DefectDescriptor>,
    pub visualization: Vec<VisualizationDescriptor>,
}

pub type OperatorBuilder =
    fn(&ParameterValue) -> std::sync::Arc<dyn crate::inspection::operator::ExecutableOperator>;

#[derive(Clone)]
pub struct BuildContract {
    pub typed_parameter_type: &'static str,
    pub executable_operator_type: &'static str,
    pub builder: OperatorBuilder,
    pub postconditions: &'static str,
}

impl std::fmt::Debug for BuildContract {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BuildContract")
            .field("typed_parameter_type", &self.typed_parameter_type)
            .field("executable_operator_type", &self.executable_operator_type)
            .field("postconditions", &self.postconditions)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionErrorDescriptor {
    pub code: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionContract {
    pub error_codes: Vec<ExecutionErrorDescriptor>,
    pub determinism_contract: String,
    pub resource_contract: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancellationObservationMode {
    BoundedByWholeInvocation,
    Cooperative,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancellationContract {
    pub observation_mode: CancellationObservationMode,
    pub checkpoints: Vec<String>,
    pub max_work_between_checkpoints: String,
    pub max_cancel_latency: std::time::Duration,
    pub cleanup_contract: String,
}

#[derive(Clone, Debug)]
pub struct OperatorDescriptor {
    pub config: OperatorConfigDescriptor,
    pub input_contract: InputContract,
    pub output_contract: OutputContract,
    pub build_contract: BuildContract,
    pub execution_contract: ExecutionContract,
    pub cancellation_contract: CancellationContract,
    pub parameter_error_codes: Vec<ParameterErrorDescriptor>,
    pub artifact_error_codes: Vec<String>,
}

/// Immutable after construction; intentionally has no mutation API.
#[derive(Debug)]
pub struct OperatorRegistry {
    descriptors: Vec<OperatorDescriptor>,
    artifact_descriptors: Vec<DerivedArtifactDescriptor>,
}

impl OperatorRegistry {
    pub const CORE_CANCELLATION_MARGIN: std::time::Duration = std::time::Duration::from_millis(200);

    pub fn new(
        descriptors: Vec<OperatorDescriptor>,
        cancellation_grace_period: std::time::Duration,
    ) -> Self {
        Self::new_with_artifacts(descriptors, vec![], cancellation_grace_period)
    }

    pub fn new_with_artifacts(
        descriptors: Vec<OperatorDescriptor>,
        artifact_descriptors: Vec<DerivedArtifactDescriptor>,
        cancellation_grace_period: std::time::Duration,
    ) -> Self {
        validate_artifact_descriptors(&artifact_descriptors, cancellation_grace_period);
        validate_descriptors(
            &descriptors,
            &artifact_descriptors,
            cancellation_grace_period,
        );
        Self {
            descriptors,
            artifact_descriptors,
        }
    }

    /// Builds the immutable v1 registry containing the sole qualified formal operator.
    #[must_use]
    pub fn formal() -> Self {
        Self::new(
            vec![crate::scheme::operators::color_mean_match::descriptor()],
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        )
    }

    pub fn descriptor(&self, operator_id: &OperatorId) -> Option<&OperatorDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| &descriptor.config.operator_id == operator_id)
    }

    pub fn descriptors(&self) -> impl ExactSizeIterator<Item = &OperatorDescriptor> {
        self.descriptors.iter()
    }

    pub fn artifact_descriptor(
        &self,
        artifact_kind: &ArtifactKind,
    ) -> Option<&DerivedArtifactDescriptor> {
        self.artifact_descriptors
            .iter()
            .find(|descriptor| &descriptor.artifact_kind == artifact_kind)
    }

    pub fn artifact_descriptors(
        &self,
    ) -> impl ExactSizeIterator<Item = &DerivedArtifactDescriptor> {
        self.artifact_descriptors.iter()
    }
}

#[cfg(test)]
mod formal_registry_tests {
    use super::*;

    #[test]
    fn formal_registry_contains_only_qualified_color_mean_match() {
        let registry = OperatorRegistry::formal();
        let descriptors: Vec<_> = registry.descriptors().collect();
        assert_eq!(descriptors.len(), 1);
        assert_eq!(
            descriptors[0].config.operator_id.as_str(),
            "color_mean_match"
        );
        assert_eq!(
            descriptors[0].cancellation_contract.max_cancel_latency,
            crate::scheme::operators::color_mean_match::MAX_CANCEL_LATENCY
        );
        assert!(
            descriptors[0]
                .cancellation_contract
                .max_cancel_latency
                .checked_add(OperatorRegistry::CORE_CANCELLATION_MARGIN)
                .unwrap()
                < crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD
        );
    }
}

impl OperatorConfigRegistry for OperatorRegistry {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.descriptor(operator_id)
            .map(|descriptor| &descriptor.config)
    }
}

fn valid_stable_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('a'..='z'))
        && value.len() <= 64
        && chars.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

fn valid_output_type(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('a'..='z'))
        && value.len() <= 128
        && chars.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '_' | '.')
        })
}

fn validate_descriptors(
    descriptors: &[OperatorDescriptor],
    artifact_descriptors: &[DerivedArtifactDescriptor],
    grace: std::time::Duration,
) {
    for (index, descriptor) in descriptors.iter().enumerate() {
        assert!(
            !descriptors[..index]
                .iter()
                .any(|other| other.config.operator_id == descriptor.config.operator_id),
            "duplicate OperatorId"
        );
        assert_eq!(
            descriptor.config.stage_output_type,
            descriptor.output_contract.stage_output_type
        );
        assert_eq!(
            descriptor.config.stage_output_fields,
            descriptor.output_contract.stage_output_fields
        );
        assert_eq!(
            descriptor.config.decision_fields,
            descriptor.output_contract.decision_fields
        );
        assert!(
            valid_output_type(&descriptor.output_contract.stage_output_type.0),
            "invalid StageOutputType"
        );
        for (field_index, field) in descriptor
            .output_contract
            .stage_output_fields
            .iter()
            .enumerate()
        {
            assert!(
                !descriptor.output_contract.stage_output_fields[..field_index]
                    .iter()
                    .any(|other| other.field_id == field.field_id),
                "duplicate output field"
            );
        }
        for (field_index, field) in descriptor
            .output_contract
            .decision_fields
            .iter()
            .enumerate()
        {
            assert!(
                !descriptor.output_contract.decision_fields[..field_index]
                    .iter()
                    .any(|other| other.field_id == field.field_id),
                "duplicate decision field"
            );
            let output = descriptor
                .output_contract
                .stage_output_fields
                .iter()
                .find(|output| output.field_id == field.output_field_id)
                .expect("decision field maps to missing output field");
            assert_eq!(
                field.value_type, output.value_type,
                "decision field type mismatch"
            );
        }
        let operator_prefix = format!(
            "operator.{}.execution.",
            descriptor.config.operator_id.as_str()
        );
        for error in &descriptor.execution_contract.error_codes {
            assert!(
                error.code.starts_with(&operator_prefix)
                    && error.code.len() > operator_prefix.len(),
                "invalid execution error namespace"
            );
        }
        let parameter_prefix = format!(
            "operator.{}.parameter.",
            descriptor.config.operator_id.as_str()
        );
        for error in &descriptor.parameter_error_codes {
            assert!(
                error.code.starts_with(&parameter_prefix)
                    && error.code.len() > parameter_prefix.len(),
                "invalid parameter error namespace"
            );
        }
        for error in &descriptor.artifact_error_codes {
            assert!(
                error.starts_with("artifact.") && error.contains(".execution."),
                "invalid artifact error namespace"
            );
        }
        assert!(!descriptor.build_contract.typed_parameter_type.is_empty());
        assert!(
            !descriptor
                .build_contract
                .executable_operator_type
                .is_empty()
        );
        assert!(!descriptor.build_contract.postconditions.is_empty());
        assert!(
            !descriptor
                .execution_contract
                .determinism_contract
                .is_empty()
        );
        assert!(!descriptor.execution_contract.resource_contract.is_empty());
        assert!(!descriptor.cancellation_contract.cleanup_contract.is_empty());
        if descriptor.cancellation_contract.observation_mode
            == CancellationObservationMode::Cooperative
        {
            assert!(!descriptor.cancellation_contract.checkpoints.is_empty());
            assert!(
                !descriptor
                    .cancellation_contract
                    .max_work_between_checkpoints
                    .is_empty()
            );
        }
        let bound = descriptor
            .cancellation_contract
            .max_cancel_latency
            .checked_add(OperatorRegistry::CORE_CANCELLATION_MARGIN)
            .expect("cancellation bound overflow");
        assert!(
            bound < grace,
            "cancellation bound must be strictly below grace period"
        );
        for input in &descriptor.input_contract.prior_outputs {
            assert!(!input.input_id.is_empty());
            assert!(
                valid_output_type(&input.expected_stage_output_type.0),
                "invalid prior output type"
            );
            assert!(
                schema_at_path(
                    &descriptor.config.parameter_contract.schema,
                    &input.binding_parameter_path
                )
                .is_some(),
                "prior output binding path is not resolvable"
            );
        }
        for artifact in &descriptor.input_contract.derived_artifacts {
            assert!(
                valid_stable_name(&artifact.artifact_kind),
                "invalid artifact kind"
            );
            let producer = artifact_descriptors
                .iter()
                .find(|producer| producer.artifact_kind.as_str() == artifact.artifact_kind)
                .expect("artifact requirement has no registered producer");
            assert_eq!(
                producer.output_type, artifact.expected_type,
                "artifact requirement type mismatch"
            );
            for path in &artifact.parameter_bindings {
                assert!(
                    schema_at_path(&descriptor.config.parameter_contract.schema, path).is_some(),
                    "artifact parameter binding is not resolvable"
                );
            }
        }
    }
}

fn validate_artifact_descriptors(
    descriptors: &[DerivedArtifactDescriptor],
    grace: std::time::Duration,
) {
    for (index, descriptor) in descriptors.iter().enumerate() {
        assert!(
            !descriptors[..index]
                .iter()
                .any(|other| other.artifact_kind == descriptor.artifact_kind),
            "duplicate ArtifactKind"
        );
        assert!(
            !descriptor.parameter_contract.is_empty(),
            "missing artifact parameter contract"
        );
        let prefix = format!("artifact.{}.execution.", descriptor.artifact_kind.as_str());
        assert!(
            !descriptor.execution_error_codes.is_empty(),
            "missing artifact execution errors"
        );
        for code in &descriptor.execution_error_codes {
            assert!(
                code.starts_with(&prefix) && code.len() > prefix.len(),
                "invalid artifact execution error namespace"
            );
        }
        assert!(
            !descriptor.cancellation_contract.cleanup_contract.is_empty(),
            "missing artifact cancellation cleanup contract"
        );
        if descriptor.cancellation_contract.observation_mode
            == CancellationObservationMode::Cooperative
        {
            assert!(
                !descriptor.cancellation_contract.checkpoints.is_empty(),
                "missing artifact cancellation checkpoints"
            );
            assert!(
                !descriptor
                    .cancellation_contract
                    .max_work_between_checkpoints
                    .is_empty(),
                "missing artifact cancellation work bound"
            );
        }
        let bound = descriptor
            .cancellation_contract
            .max_cancel_latency
            .checked_add(OperatorRegistry::CORE_CANCELLATION_MARGIN)
            .expect("artifact cancellation bound overflow");
        assert!(
            bound < grace,
            "artifact cancellation bound must be strictly below grace period"
        );
    }
}

fn schema_at_path<'a>(
    mut schema: &'a ParameterSchema,
    path: &ParameterPath,
) -> Option<&'a ParameterSchema> {
    for segment in &path.segments {
        match (schema, segment) {
            (ParameterSchema::Object { fields }, ParameterPathSegment::Field(id)) => {
                schema = &fields.iter().find(|field| &field.field_id == id)?.schema;
            }
            (ParameterSchema::Array { item_schema, .. }, ParameterPathSegment::Index(_)) => {
                schema = item_schema
            }
            (
                ParameterSchema::StageOutputReference { .. },
                ParameterPathSegment::ReferenceStageId | ParameterPathSegment::ReferenceFieldId,
            ) => {}
            _ => return None,
        }
    }
    Some(schema)
}

pub trait OperatorConfigRegistry {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor>;
}

pub(crate) fn validate_parameters(
    operator_id: &OperatorId,
    contract: &ParameterContract,
    value: &ParameterValue,
) -> Result<(), ParameterValidationError> {
    validate_schema(operator_id, &contract.schema, value, ParameterPath::root())?;
    for rule in &contract.validation_rules {
        rule(value)?;
    }
    Ok(())
}

fn invalid(
    operator_id: &OperatorId,
    path: ParameterPath,
    suffix: &str,
    diagnostic: &str,
) -> ParameterValidationError {
    ParameterValidationError {
        path,
        code: format!("operator.{}.parameter.{suffix}", operator_id.as_str()),
        diagnostic: diagnostic.into(),
    }
}

fn validate_schema(
    operator_id: &OperatorId,
    schema: &ParameterSchema,
    value: &ParameterValue,
    path: ParameterPath,
) -> Result<(), ParameterValidationError> {
    match (schema, value) {
        (ParameterSchema::Bool, ParameterValue::Bool(_)) => Ok(()),
        (ParameterSchema::Int64 { minimum, maximum }, ParameterValue::Int64(value)) => {
            if minimum.is_some_and(|minimum| *value < minimum)
                || maximum.is_some_and(|maximum| *value > maximum)
            {
                Err(invalid(
                    operator_id,
                    path,
                    "out_of_range",
                    "Int64 parameter is outside its allowed range",
                ))
            } else {
                Ok(())
            }
        }
        (ParameterSchema::Float64 { minimum, maximum }, ParameterValue::Float64(value)) => {
            let value = value.get();
            let below = minimum
                .is_some_and(|b| value < b.value.get() || (!b.inclusive && value == b.value.get()));
            let above = maximum
                .is_some_and(|b| value > b.value.get() || (!b.inclusive && value == b.value.get()));
            if below || above {
                Err(invalid(
                    operator_id,
                    path,
                    "out_of_range",
                    "Float64 parameter is outside its allowed range",
                ))
            } else {
                Ok(())
            }
        }
        (
            ParameterSchema::String {
                min_length,
                max_length,
            },
            ParameterValue::String(value),
        ) => {
            if !(*min_length..=*max_length).contains(&value.chars().count()) {
                Err(invalid(
                    operator_id,
                    path,
                    "invalid_length",
                    "string parameter has an invalid length",
                ))
            } else {
                Ok(())
            }
        }
        (ParameterSchema::Enum { variants }, ParameterValue::String(value)) => {
            if variants.iter().any(|variant| variant == value) {
                Ok(())
            } else {
                Err(invalid(
                    operator_id,
                    path,
                    "invalid_enum",
                    "enum parameter is not an allowed variant",
                ))
            }
        }
        (ParameterSchema::Object { fields }, ParameterValue::Object(values)) => {
            for field in fields {
                let field_path = path
                    .clone()
                    .with(ParameterPathSegment::Field(field.field_id.clone()));
                match values
                    .iter()
                    .find(|(name, _)| name == field.field_id.as_str())
                {
                    Some((_, value)) => {
                        validate_schema(operator_id, &field.schema, value, field_path)?
                    }
                    None if field.required => {
                        return Err(invalid(
                            operator_id,
                            field_path,
                            "missing_field",
                            "required parameter field is missing",
                        ));
                    }
                    None => {}
                }
            }
            for (name, _) in values {
                if !fields.iter().any(|field| field.field_id.as_str() == name) {
                    return Err(invalid(
                        operator_id,
                        path,
                        "unknown_field",
                        "parameter object contains an undeclared field",
                    ));
                }
            }
            Ok(())
        }
        (
            ParameterSchema::Array {
                item_schema,
                min_items,
                max_items,
            },
            ParameterValue::Array(values),
        ) => {
            if !(*min_items..=*max_items).contains(&values.len()) {
                return Err(invalid(
                    operator_id,
                    path,
                    "invalid_length",
                    "array parameter has an invalid length",
                ));
            }
            for (index, value) in values.iter().enumerate() {
                let item_path = path
                    .clone()
                    .with_index(index)
                    .expect("usize index must fit u64");
                validate_schema(operator_id, item_schema, value, item_path)?;
            }
            Ok(())
        }
        (ParameterSchema::StageOutputReference { .. }, ParameterValue::Object(values)) => {
            validate_reference_shape(operator_id, values, path)
        }
        _ => Err(invalid(
            operator_id,
            path,
            "invalid_type",
            "parameter value has the wrong type",
        )),
    }
}

fn validate_reference_shape(
    operator_id: &OperatorId,
    values: &[(String, ParameterValue)],
    path: ParameterPath,
) -> Result<(), ParameterValidationError> {
    for (name, segment) in [
        ("stage_id", ParameterPathSegment::ReferenceStageId),
        ("field_id", ParameterPathSegment::ReferenceFieldId),
    ] {
        let member_path = path.clone().with(segment.clone());
        match values.iter().find(|(key, _)| key == name) {
            Some((_, ParameterValue::String(value)))
                if match segment {
                    ParameterPathSegment::ReferenceStageId => StageId::new(value).is_ok(),
                    ParameterPathSegment::ReferenceFieldId => {
                        StageOutputFieldId::new(value).is_ok()
                    }
                    _ => unreachable!("closed reference member paths"),
                } => {}
            Some(_) => {
                return Err(invalid(
                    operator_id,
                    member_path,
                    "invalid_reference",
                    "reference member is not a valid identifier string",
                ));
            }
            None => {
                return Err(invalid(
                    operator_id,
                    member_path,
                    "missing_field",
                    "reference member is missing",
                ));
            }
        }
    }
    if values
        .iter()
        .any(|(name, _)| name != "stage_id" && name != "field_id")
    {
        return Err(invalid(
            operator_id,
            path,
            "unknown_field",
            "reference contains an undeclared field",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> ParameterFieldId {
        ParameterFieldId::new(value).unwrap()
    }
    fn operator() -> OperatorId {
        OperatorId::new("test").unwrap()
    }

    #[test]
    fn object_declaration_order_and_array_index_determine_first_error() {
        let schema = ParameterSchema::Object {
            fields: vec![
                ParameterField {
                    field_id: id("first"),
                    required: true,
                    schema: ParameterSchema::Bool,
                },
                ParameterField {
                    field_id: id("items"),
                    required: true,
                    schema: ParameterSchema::Array {
                        item_schema: Box::new(ParameterSchema::Int64 {
                            minimum: Some(0),
                            maximum: None,
                        }),
                        min_items: 1,
                        max_items: 2,
                    },
                },
            ],
        };
        let value = ParameterValue::Object(vec![(
            "items".into(),
            ParameterValue::Array(vec![ParameterValue::Int64(-1)]),
        )]);
        let error = validate_parameters(
            &operator(),
            &ParameterContract {
                schema,
                validation_rules: vec![],
            },
            &value,
        )
        .unwrap_err();
        assert_eq!(error.code, "operator.test.parameter.missing_field");
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::Field(id("first"))]
        );
    }

    #[test]
    fn null_conversion_unknown_fields_and_bad_references_are_rejected() {
        let contract = ParameterContract {
            schema: ParameterSchema::Bool,
            validation_rules: vec![],
        };
        assert!(validate_parameters(&operator(), &contract, &ParameterValue::Null).is_err());
        assert!(validate_parameters(&operator(), &contract, &ParameterValue::Int64(1)).is_err());
        let reference = ParameterContract {
            schema: ParameterSchema::StageOutputReference {
                expected_stage_output_type: StageOutputType("x".into()),
                expected_field_type: ExpressionType::Bool,
            },
            validation_rules: vec![],
        };
        let error = validate_parameters(
            &operator(),
            &reference,
            &ParameterValue::Object(vec![(
                "stage_id".into(),
                ParameterValue::String("bad id".into()),
            )]),
        )
        .unwrap_err();
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::ReferenceStageId]
        );
        let error = validate_parameters(
            &operator(),
            &reference,
            &ParameterValue::Object(vec![
                (
                    "stage_id".into(),
                    ParameterValue::String("valid_stage".into()),
                ),
                (
                    "field_id".into(),
                    ParameterValue::String("bad field".into()),
                ),
            ]),
        )
        .unwrap_err();
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::ReferenceFieldId]
        );
    }

    fn never_build(
        _: &ParameterValue,
    ) -> std::sync::Arc<dyn crate::inspection::operator::ExecutableOperator> {
        panic!("test builder is never invoked")
    }

    fn full_descriptor(id_value: &str) -> OperatorDescriptor {
        let operator_id = OperatorId::new(id_value).unwrap();
        let output_field = StageOutputFieldDescriptor {
            field_id: StageOutputFieldId::new("matched").unwrap(),
            value_type: ExpressionType::Bool,
        };
        let decision_field = DecisionFieldDescriptor {
            field_id: DecisionFieldId::new("matched").unwrap(),
            output_field_id: output_field.field_id.clone(),
            value_type: ExpressionType::Bool,
        };
        let output_type = StageOutputType("test.output.v1".into());
        let config = OperatorConfigDescriptor {
            operator_id,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Bool,
                validation_rules: vec![],
            },
            stage_output_type: output_type.clone(),
            stage_output_fields: vec![output_field.clone()],
            decision_fields: vec![decision_field.clone()],
        };
        OperatorDescriptor {
            config,
            input_contract: InputContract {
                frame_access: FrameAccess::Required,
                prior_outputs: vec![],
                derived_artifacts: vec![],
            },
            output_contract: OutputContract {
                stage_output_type: output_type,
                stage_output_fields: vec![output_field],
                decision_fields: vec![decision_field],
                measurements: vec![],
                defects: vec![],
                visualization: vec![],
            },
            build_contract: BuildContract {
                typed_parameter_type: "TestParameters",
                executable_operator_type: "TestOperator",
                builder: never_build,
                postconditions: "immutable executable",
            },
            execution_contract: ExecutionContract {
                error_codes: vec![ExecutionErrorDescriptor {
                    code: format!("operator.{id_value}.execution.failed"),
                }],
                determinism_contract: "same explicit inputs produce same output".into(),
                resource_contract: "constant temporary memory".into(),
            },
            cancellation_contract: CancellationContract {
                observation_mode: CancellationObservationMode::BoundedByWholeInvocation,
                checkpoints: vec![],
                max_work_between_checkpoints: String::new(),
                max_cancel_latency: std::time::Duration::from_millis(99),
                cleanup_contract: "no retained borrows".into(),
            },
            parameter_error_codes: vec![ParameterErrorDescriptor {
                code: format!("operator.{id_value}.parameter.invalid"),
                path: ParameterPath::root(),
            }],
            artifact_error_codes: vec!["artifact.test.execution.failed".into()],
        }
    }

    #[test]
    fn valid_registry_has_deterministic_read_only_queries() {
        let registry = OperatorRegistry::new(
            vec![full_descriptor("first"), full_descriptor("second")],
            std::time::Duration::from_millis(300),
        );
        assert_eq!(registry.descriptors().count(), 2);
        assert_eq!(
            registry
                .get(&OperatorId::new("second").unwrap())
                .unwrap()
                .operator_id
                .as_str(),
            "second"
        );
        assert!(registry.get(&OperatorId::new("missing").unwrap()).is_none());
    }

    #[test]
    #[should_panic(expected = "duplicate OperatorId")]
    fn duplicate_operator_ids_are_rejected() {
        OperatorRegistry::new(
            vec![full_descriptor("same"), full_descriptor("same")],
            std::time::Duration::from_secs(1),
        );
    }

    #[test]
    #[should_panic(expected = "strictly below")]
    fn cancellation_bound_equal_to_grace_is_rejected() {
        OperatorRegistry::new(
            vec![full_descriptor("test")],
            std::time::Duration::from_millis(299),
        );
    }

    #[test]
    fn malformed_mapping_and_error_namespaces_are_rejected() {
        let mut mapping = full_descriptor("mapping");
        mapping.output_contract.decision_fields[0].value_type = ExpressionType::String;
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![mapping],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );

        let mut parameter = full_descriptor("parameter");
        parameter.parameter_error_codes[0].code = "parameters.invalid".into();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![parameter],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );

        let mut execution = full_descriptor("execution");
        execution.execution_contract.error_codes[0].code = "wrong.execution.failed".into();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![execution],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );

        let mut artifact = full_descriptor("artifact");
        artifact.artifact_error_codes[0] = "artifact.test.parameter.failed".into();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![artifact],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );
    }

    #[test]
    fn duplicate_fields_invalid_types_and_incomplete_contracts_are_rejected() {
        let mut duplicate = full_descriptor("duplicate");
        duplicate
            .output_contract
            .stage_output_fields
            .push(duplicate.output_contract.stage_output_fields[0].clone());
        duplicate.config.stage_output_fields =
            duplicate.output_contract.stage_output_fields.clone();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![duplicate],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );

        let mut invalid_type = full_descriptor("invalid_type");
        invalid_type.output_contract.stage_output_type = StageOutputType("Bad Type".into());
        invalid_type.config.stage_output_type =
            invalid_type.output_contract.stage_output_type.clone();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![invalid_type],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );

        let mut incomplete = full_descriptor("incomplete");
        incomplete.execution_contract.resource_contract.clear();
        assert!(
            std::panic::catch_unwind(|| OperatorRegistry::new(
                vec![incomplete],
                std::time::Duration::from_secs(1)
            ))
            .is_err()
        );
    }
}
