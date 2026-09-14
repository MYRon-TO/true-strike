//! Read-only operator editor catalog derived from the validated operator registry.

use crate::domain::id::{DecisionFieldId, OperatorId};

use super::ExpressionType;
use super::registry::OperatorRegistry;
use crate::scheme_config::{
    OperatorAuthoringCapability, OperatorConfigDescriptor, OperatorDescriptorCatalog,
    OperatorEditorCapability,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorEditorDecisionField {
    pub field_id: DecisionFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorEditorEntry {
    pub operator_id: OperatorId,
    pub display_name: String,
    pub editor_capability: Option<OperatorEditorCapability>,
    pub authoring_capability: Option<OperatorAuthoringCapability>,
    pub decision_fields: Vec<OperatorEditorDecisionField>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorEditorCatalog {
    entries: Vec<OperatorEditorEntry>,
}

impl OperatorEditorCatalog {
    #[must_use]
    pub fn from_registry(registry: &OperatorRegistry) -> Self {
        Self::from_catalog(registry)
    }

    pub fn from_catalog(catalog: &impl OperatorDescriptorCatalog) -> Self {
        let entries = catalog
            .descriptors()
            .map(Self::entry_from_descriptor)
            .collect();
        Self { entries }
    }

    fn entry_from_descriptor(descriptor: &OperatorConfigDescriptor) -> OperatorEditorEntry {
        let decision_fields = descriptor
            .decision_fields
            .iter()
            .map(|field| OperatorEditorDecisionField {
                field_id: field.field_id.clone(),
                value_type: field.value_type,
            })
            .collect();

        OperatorEditorEntry {
            operator_id: descriptor.operator_id.clone(),
            display_name: descriptor.editor_display_name.clone(),
            editor_capability: descriptor.editor_capability,
            authoring_capability: descriptor.authoring_capability,
            decision_fields,
        }
    }

    #[must_use]
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &OperatorEditorEntry> {
        self.entries.iter()
    }

    #[must_use]
    pub fn entry(&self, operator_id: &OperatorId) -> Option<&OperatorEditorEntry> {
        self.entries
            .iter()
            .find(|entry| &entry.operator_id == operator_id)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn from_entries_for_test(entries: Vec<OperatorEditorEntry>) -> Self {
        Self { entries }
    }
}

impl From<&OperatorRegistry> for OperatorEditorCatalog {
    fn from(registry: &OperatorRegistry) -> Self {
        Self::from_registry(registry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::{DecisionFieldId, OperatorId, StageOutputFieldId};
    use crate::scheme::ParameterPath;
    use crate::scheme::registry::*;

    fn descriptor(
        id: &str,
        display_name: &str,
        decision_fields: Vec<DecisionFieldDescriptor>,
    ) -> OperatorDescriptor {
        let operator_id = OperatorId::new(id).unwrap();
        let output_fields = vec![
            StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            },
            StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("score").unwrap(),
                value_type: ExpressionType::Float64,
            },
        ];
        let output_type = StageOutputType("test.output.v1".into());
        OperatorDescriptor {
            config: OperatorConfigDescriptor {
                operator_id,
                editor_display_name: display_name.into(),
                editor_capability: None,
                authoring_capability: None,
                parameter_contract: ParameterContract {
                    schema: ParameterSchema::Bool,
                    schema_error_mapper: None,
                    validation_rules: vec![],
                },
                stage_output_type: output_type.clone(),
                stage_output_fields: output_fields.clone(),
                decision_fields: decision_fields.clone(),
            },
            input_contract: InputContract {
                frame_access: FrameAccess::Required,
                prior_outputs: vec![],
                derived_artifacts: vec![],
            },
            output_contract: OutputContract {
                stage_output_type: output_type,
                stage_output_fields: output_fields,
                decision_fields,
                measurements: vec![],
                defects: vec![],
                visualization: vec![],
            },
            build_contract: BuildContract {
                typed_parameter_type: "TestParameters",
                executable_operator_type: "TestOperator",
                builder: |_| panic!("test builder is never invoked"),
                postconditions: "immutable executable",
            },
            execution_contract: ExecutionContract {
                error_codes: vec![ExecutionErrorDescriptor {
                    code: format!("operator.{id}.execution.failed"),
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
                code: format!("operator.{id}.parameter.invalid"),
                path: ParameterPath::root(),
            }],
            artifact_error_codes: vec!["artifact.test.execution.failed".into()],
        }
    }

    #[test]
    fn catalog_preserves_registry_and_decision_field_order() {
        let registry = OperatorRegistry::new(
            vec![
                descriptor(
                    "first",
                    "Display first",
                    vec![
                        DecisionFieldDescriptor {
                            field_id: DecisionFieldId::new("matched").unwrap(),
                            output_field_id: StageOutputFieldId::new("matched").unwrap(),
                            value_type: ExpressionType::Bool,
                        },
                        DecisionFieldDescriptor {
                            field_id: DecisionFieldId::new("score").unwrap(),
                            output_field_id: StageOutputFieldId::new("score").unwrap(),
                            value_type: ExpressionType::Float64,
                        },
                    ],
                ),
                descriptor(
                    "second",
                    "Display second",
                    vec![DecisionFieldDescriptor {
                        field_id: DecisionFieldId::new("matched").unwrap(),
                        output_field_id: StageOutputFieldId::new("matched").unwrap(),
                        value_type: ExpressionType::Bool,
                    }],
                ),
            ],
            std::time::Duration::from_secs(1),
        );
        let catalog = OperatorEditorCatalog::from_registry(&registry);
        let entries: Vec<_> = catalog.entries().collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].operator_id.as_str(), "first");
        assert_eq!(entries[0].display_name, "Display first");
        assert_eq!(
            entries[0]
                .decision_fields
                .iter()
                .map(|field| (field.field_id.as_str(), field.value_type))
                .collect::<Vec<_>>(),
            vec![
                ("matched", ExpressionType::Bool),
                ("score", ExpressionType::Float64)
            ]
        );
        assert_eq!(entries[1].operator_id.as_str(), "second");
        assert_eq!(entries[1].display_name, "Display second");
        assert_eq!(entries[1].decision_fields.len(), 1);
        assert_eq!(entries[1].decision_fields[0].field_id.as_str(), "matched");
        assert_eq!(
            entries[1].decision_fields[0].value_type,
            ExpressionType::Bool
        );
    }

    #[test]
    fn formal_catalog_exposes_shape_descriptor_without_special_cases() {
        let registry = OperatorRegistry::formal(std::time::Duration::MAX);
        let catalog = OperatorEditorCatalog::from_registry(&registry);
        let entries = catalog.entries().collect::<Vec<_>>();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.operator_id.as_str())
                .collect::<Vec<_>>(),
            ["color_mean_match", "shape_template_match"]
        );
        let shape = entries[1];
        assert_eq!(shape.display_name, "轮廓模板匹配");
        assert_eq!(
            entries[0].editor_capability,
            Some(OperatorEditorCapability::ColorMeanMatch)
        );
        assert_eq!(
            entries[0].authoring_capability,
            Some(OperatorAuthoringCapability::ColorTarget)
        );
        assert_eq!(
            shape.editor_capability,
            Some(OperatorEditorCapability::ShapeTemplateMatch)
        );
        assert_eq!(
            shape.authoring_capability,
            Some(OperatorAuthoringCapability::ShapeTemplate)
        );
        assert_eq!(
            shape
                .decision_fields
                .iter()
                .map(|field| (field.field_id.as_str(), field.value_type))
                .collect::<Vec<_>>(),
            [
                ("matched", ExpressionType::Bool),
                ("score", ExpressionType::Float64),
                ("edge_coverage", ExpressionType::Float64),
                ("missing_ratio", ExpressionType::Float64),
            ]
        );
    }

    #[test]
    fn empty_registry_produces_empty_catalog() {
        let registry = OperatorRegistry::new(vec![], std::time::Duration::from_secs(1));
        let catalog = OperatorEditorCatalog::from_registry(&registry);
        assert!(catalog.entries().next().is_none());
    }

    #[test]
    fn catalog_matches_registry_entries_exactly() {
        let registry = OperatorRegistry::new(
            vec![
                descriptor(
                    "first",
                    "Display first",
                    vec![
                        DecisionFieldDescriptor {
                            field_id: DecisionFieldId::new("matched").unwrap(),
                            output_field_id: StageOutputFieldId::new("matched").unwrap(),
                            value_type: ExpressionType::Bool,
                        },
                        DecisionFieldDescriptor {
                            field_id: DecisionFieldId::new("score").unwrap(),
                            output_field_id: StageOutputFieldId::new("score").unwrap(),
                            value_type: ExpressionType::Float64,
                        },
                    ],
                ),
                descriptor(
                    "second",
                    "Display second",
                    vec![DecisionFieldDescriptor {
                        field_id: DecisionFieldId::new("matched").unwrap(),
                        output_field_id: StageOutputFieldId::new("matched").unwrap(),
                        value_type: ExpressionType::Bool,
                    }],
                ),
            ],
            std::time::Duration::from_secs(1),
        );
        let catalog = OperatorEditorCatalog::from_registry(&registry);
        let registry_entries: Vec<_> = registry.descriptors().collect();
        let catalog_entries: Vec<_> = catalog.entries().collect();
        assert_eq!(registry_entries.len(), catalog_entries.len());
        for (registry_descriptor, catalog_entry) in
            registry_entries.iter().zip(catalog_entries.iter())
        {
            assert_eq!(
                catalog_entry.operator_id,
                registry_descriptor.config.operator_id
            );
            assert_eq!(
                catalog_entry.display_name,
                registry_descriptor.config.editor_display_name
            );
            assert_eq!(
                catalog_entry.decision_fields.len(),
                registry_descriptor.output_contract.decision_fields.len()
            );
            for (catalog_field, registry_field) in catalog_entry
                .decision_fields
                .iter()
                .zip(registry_descriptor.output_contract.decision_fields.iter())
            {
                assert_eq!(catalog_field.field_id, registry_field.field_id);
                assert_eq!(catalog_field.value_type, registry_field.value_type);
            }
        }
    }

    #[test]
    fn catalog_trait_fake_uses_the_same_ordered_descriptors_for_lookup_and_enumeration() {
        struct FakeCatalog(Vec<OperatorConfigDescriptor>);

        impl OperatorDescriptorCatalog for FakeCatalog {
            fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
                self.0
                    .iter()
                    .find(|descriptor| &descriptor.operator_id == id)
            }

            fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
                Box::new(self.0.iter())
            }
        }

        let catalog = FakeCatalog(vec![
            descriptor("second", "Second", vec![]).config,
            descriptor("first", "First", vec![]).config,
        ]);
        assert_eq!(
            catalog
                .get(&OperatorId::new("first").unwrap())
                .unwrap()
                .editor_display_name,
            "First"
        );

        let editor = OperatorEditorCatalog::from_catalog(&catalog);
        let ids: Vec<_> = editor
            .entries()
            .map(|entry| entry.operator_id.as_str())
            .collect();
        assert_eq!(ids, ["second", "first"]);
    }
}
