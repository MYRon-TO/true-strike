//! Schema parameter validation and registry invariants, split from the contract types.

use super::*;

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

fn valid_editor_display_name(value: &str) -> bool {
    let scalar_count = value.chars().count();
    (1..=128).contains(&scalar_count) && !value.chars().any(char::is_control)
}

fn collect_schema_error_probes(
    operator_id: &OperatorId,
    schema: &ParameterSchema,
    path: ParameterPath,
    probes: &mut Vec<ParameterValidationError>,
) {
    let probe = |path: ParameterPath, suffix: &str| {
        invalid(
            operator_id,
            path,
            suffix,
            "schema mapper initialization probe",
        )
    };
    probes.push(probe(path.clone(), "invalid_type"));
    match schema {
        ParameterSchema::Bool => {}
        ParameterSchema::Int64 { minimum, maximum } => {
            if minimum.is_some() || maximum.is_some() {
                probes.push(probe(path, "out_of_range"));
            }
        }
        ParameterSchema::Float64 { minimum, maximum } => {
            if minimum.is_some() || maximum.is_some() {
                probes.push(probe(path, "out_of_range"));
            }
        }
        ParameterSchema::String { .. } => probes.push(probe(path, "invalid_length")),
        ParameterSchema::Enum { .. } => probes.push(probe(path, "invalid_enum")),
        ParameterSchema::Object { fields } => {
            for field in fields {
                let field_path = path
                    .clone()
                    .with(ParameterPathSegment::Field(field.field_id.clone()));
                if field.required {
                    probes.push(probe(field_path.clone(), "missing_field"));
                }
                collect_schema_error_probes(operator_id, &field.schema, field_path, probes);
            }
            probes.push(probe(path, "unknown_field"));
        }
        ParameterSchema::Array { item_schema, .. } => {
            probes.push(probe(path.clone(), "invalid_length"));
            let item_path = path.with_index(0).expect("zero index must fit u64");
            collect_schema_error_probes(operator_id, item_schema, item_path, probes);
        }
        ParameterSchema::StageOutputReference { .. } => {
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceStageId),
                "missing_field",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceStageId),
                "invalid_reference",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceFieldId),
                "missing_field",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceFieldId),
                "invalid_reference",
            ));
            probes.push(probe(path, "unknown_field"));
        }
    }
}

pub(super) fn validate_descriptors(
    descriptors: &[OperatorDescriptor],
    artifact_descriptors: &[DerivedArtifactDescriptor],
    grace: std::time::Duration,
) {
    for (index, descriptor) in descriptors.iter().enumerate() {
        assert!(
            valid_editor_display_name(&descriptor.editor_display_name),
            "invalid editor display name"
        );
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
        let mut previous_semantic_order = None;
        for (visualization_index, visualization) in
            descriptor.output_contract.visualization.iter().enumerate()
        {
            assert!(
                !descriptor.output_contract.visualization[..visualization_index]
                    .iter()
                    .any(|other| other.semantic == visualization.semantic),
                "duplicate visualization semantic"
            );
            let semantic_order = match visualization.semantic {
                VisualizationSemantic::SearchRegion => 0,
                VisualizationSemantic::ExpectedTemplate => 1,
                VisualizationSemantic::BestMatch => 2,
                VisualizationSemantic::MissingTemplate => 3,
            };
            assert!(
                previous_semantic_order.is_none_or(|previous| semantic_order > previous),
                "visualization semantics are in an unstable order"
            );
            previous_semantic_order = Some(semantic_order);
            let expected_kind = match visualization.semantic {
                VisualizationSemantic::SearchRegion => VisualizationGeometryKind::PixelRect,
                VisualizationSemantic::ExpectedTemplate
                | VisualizationSemantic::BestMatch
                | VisualizationSemantic::MissingTemplate => {
                    VisualizationGeometryKind::PixelPointSet
                }
            };
            assert_eq!(
                visualization.geometry_kind, expected_kind,
                "visualization semantic/geometry mismatch"
            );
            assert_eq!(
                visualization.coordinate_system,
                VisualizationCoordinateSystem::FramePixelTopLeftV1,
                "unsupported visualization coordinate system"
            );
            match visualization.geometry_kind {
                VisualizationGeometryKind::PixelRect => assert_eq!(
                    visualization.max_elements, 1,
                    "rectangle visualization must contribute exactly one element"
                ),
                VisualizationGeometryKind::PixelPointSet => assert!(
                    visualization.max_elements <= VisualizationDescriptor::MAX_POINT_ELEMENTS,
                    "visualization point maximum exceeds hard ceiling"
                ),
            }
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
        if let Some(mapper) = descriptor.config.parameter_contract.schema_error_mapper {
            let mut probes = Vec::new();
            collect_schema_error_probes(
                &descriptor.config.operator_id,
                &descriptor.config.parameter_contract.schema,
                ParameterPath::root(),
                &mut probes,
            );
            for original in probes {
                let mapped = mapper(original.clone());
                assert_eq!(
                    mapped.path, original.path,
                    "schema mapper must preserve error path"
                );
                assert!(
                    descriptor
                        .parameter_error_codes
                        .iter()
                        .any(|declared| declared.code == mapped.code),
                    "schema mapper produced an undeclared parameter error code"
                );
            }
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

pub(super) fn validate_artifact_descriptors(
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

pub(crate) fn validate_parameters(
    operator_id: &OperatorId,
    contract: &ParameterContract,
    value: &ParameterValue,
) -> Result<(), ParameterValidationError> {
    if let Err(error) = validate_schema(operator_id, &contract.schema, value, ParameterPath::root())
    {
        return Err(match contract.schema_error_mapper {
            Some(mapper) => mapper(error),
            None => error,
        });
    }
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
