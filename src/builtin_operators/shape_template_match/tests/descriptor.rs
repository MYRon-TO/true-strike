use super::super::*;
use crate::execution_contracts::{VisualizationCoordinateSystem, VisualizationGeometryKind};

use crate::scheme::model::ExpressionType;
use crate::scheme::registry::{CancellationObservationMode, FrameAccess, OperatorRegistry};

#[test]
fn descriptor_is_complete_and_self_validating() {
    let descriptor = descriptor();
    assert_eq!(descriptor.config.operator_id.as_str(), OPERATOR_ID);
    assert_eq!(descriptor.config.stage_output_type.0, STAGE_OUTPUT_TYPE);
    assert_eq!(
        descriptor.input_contract.frame_access,
        FrameAccess::Required
    );
    assert!(descriptor.input_contract.prior_outputs.is_empty());
    assert!(descriptor.input_contract.derived_artifacts.is_empty());
    assert_eq!(
        descriptor
            .output_contract
            .stage_output_fields
            .iter()
            .map(|field| field.field_id.as_str())
            .collect::<Vec<_>>(),
        [
            "matched",
            "score",
            "translation_x",
            "translation_y",
            "rotation_deg",
            "edge_coverage",
            "missing_ratio"
        ]
    );
    assert_eq!(
        descriptor
            .output_contract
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
    assert_eq!(
        descriptor
            .output_contract
            .measurements
            .iter()
            .map(|measurement| {
                (
                    measurement.field_id.as_str(),
                    measurement.value_type,
                    measurement.unit.as_str(),
                )
            })
            .collect::<Vec<_>>(),
        [
            ("score", ExpressionType::Float64, "unitless"),
            ("translation_x", ExpressionType::Float64, "pixels"),
            ("translation_y", ExpressionType::Float64, "pixels"),
            ("rotation_deg", ExpressionType::Float64, "degrees"),
            ("edge_coverage", ExpressionType::Float64, "unitless"),
            ("missing_ratio", ExpressionType::Float64, "unitless"),
        ]
    );
    assert!(descriptor.output_contract.defects.is_empty());
    assert_eq!(
        descriptor
            .output_contract
            .visualization
            .iter()
            .map(|item| (
                item.semantic,
                item.geometry_kind,
                item.coordinate_system,
                item.max_elements
            ))
            .collect::<Vec<_>>(),
        vec![
            (
                VisualizationSemantic::SearchRegion,
                VisualizationGeometryKind::PixelRect,
                VisualizationCoordinateSystem::FramePixelTopLeftV1,
                1
            ),
            (
                VisualizationSemantic::ExpectedTemplate,
                VisualizationGeometryKind::PixelPointSet,
                VisualizationCoordinateSystem::FramePixelTopLeftV1,
                8192
            ),
            (
                VisualizationSemantic::BestMatch,
                VisualizationGeometryKind::PixelPointSet,
                VisualizationCoordinateSystem::FramePixelTopLeftV1,
                8192
            ),
            (
                VisualizationSemantic::MissingTemplate,
                VisualizationGeometryKind::PixelPointSet,
                VisualizationCoordinateSystem::FramePixelTopLeftV1,
                8192
            ),
        ]
    );
    assert_eq!(
        descriptor.cancellation_contract.observation_mode,
        CancellationObservationMode::Cooperative
    );
    assert_eq!(
        descriptor.cancellation_contract.max_cancel_latency,
        std::time::Duration::from_millis(250)
    );
    assert_eq!(descriptor.config.editor_display_name, "轮廓模板匹配");
    assert_eq!(
        descriptor
            .execution_contract
            .error_codes
            .iter()
            .map(|error| error.code.as_str())
            .collect::<Vec<_>>(),
        [
            "operator.shape_template_match.execution.preprocessing_failed",
            "operator.shape_template_match.execution.internal_capacity_exceeded",
        ]
    );
    assert!(
        descriptor
            .execution_contract
            .resource_contract
            .contains("18,624,512 bytes")
    );

    let registry = OperatorRegistry::new(
        vec![descriptor],
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    );
    assert_eq!(registry.descriptors().len(), 1);
    let formal = OperatorRegistry::formal(crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD);
    assert_eq!(
        formal
            .descriptors()
            .map(|descriptor| descriptor.config.operator_id.as_str())
            .collect::<Vec<_>>(),
        ["color_mean_match", "shape_template_match"]
    );
    assert!(
        formal
            .descriptor(&OperatorId::new(OPERATOR_ID).unwrap())
            .is_some()
    );
}
