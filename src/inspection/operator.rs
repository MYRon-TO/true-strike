//! Synchronous operator execution boundary and runtime output-contract checks.

use std::sync::Arc;

use crate::domain::{frame::Frame, id::StageId};
use crate::inspection::artifact::{
    ArtifactKey, DerivedArtifactOutcome, ErasedArtifactOutcome, ErasedArtifactRequest,
};
use crate::inspection::cancellation::CancellationObserver;
use crate::inspection::result::{
    Defect, Measurement, StageOutput, StageOutputValue, Visualization, VisualizationGeometry,
};
use crate::scheme::registry::OutputContract;
use std::any::Any;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorExecutionError {
    pub code: String,
    pub diagnostic: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OperatorOutcome {
    Completed {
        output: StageOutput,
        measurements: Vec<Measurement>,
        defects: Vec<Defect>,
        visualization: Visualization,
    },
    Failed(OperatorExecutionError),
    Cancelled,
}

/// A statically bound prior output. The execution context exposes no arbitrary stage lookup.
#[derive(Clone, Debug)]
pub struct BoundPriorOutput {
    pub input_id: String,
    pub output: Arc<StageOutput>,
}

/// Restricted task provider capability. Its erased method accepts only requests created from typed keys.
pub trait ArtifactProvider {
    #[doc(hidden)]
    fn request_erased(
        &mut self,
        _request: ErasedArtifactRequest,
        _wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        panic!("artifact requests are unavailable")
    }
}

impl dyn ArtifactProvider + '_ {
    pub fn request<T: Any + Send + Sync>(
        &mut self,
        key: &ArtifactKey<T>,
        wrapper_error_code: &str,
    ) -> DerivedArtifactOutcome<T> {
        match self.request_erased(ErasedArtifactRequest::typed(key), wrapper_error_code) {
            ErasedArtifactOutcome::Completed(value) => DerivedArtifactOutcome::Completed(
                value
                    .downcast::<T>()
                    .expect("provider returned the wrong Rust artifact type"),
            ),
            ErasedArtifactOutcome::Failed(error) => DerivedArtifactOutcome::Failed(error),
            ErasedArtifactOutcome::Cancelled => DerivedArtifactOutcome::Cancelled,
        }
    }
}

pub struct OperatorExecutionContext<'a> {
    /// The stage currently invoking the operator; used to attribute emitted values.
    pub stage_id: &'a StageId,
    pub frame: Option<&'a Frame>,
    pub prior_outputs: &'a [BoundPriorOutput],
    pub artifacts: &'a mut dyn ArtifactProvider,
    pub cancellation: &'a CancellationObserver,
}

pub trait ExecutableOperator: Send + Sync {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome;
}

/// Panics on an operator implementation bug before an output enters accumulated context.
pub fn assert_output_contract(output: &StageOutput, contract: &OutputContract) {
    assert_eq!(
        output.output_type, contract.stage_output_type,
        "operator returned the wrong nominal StageOutput type"
    );
    assert_eq!(
        output.fields.len(),
        contract.stage_output_fields.len(),
        "operator returned the wrong StageOutput field count"
    );
    for (actual, expected) in output.fields.iter().zip(&contract.stage_output_fields) {
        assert_eq!(
            actual.field_id, expected.field_id,
            "operator returned StageOutput fields in the wrong order"
        );
        let actual_type = match actual.value {
            StageOutputValue::Bool(_) => crate::scheme::ExpressionType::Bool,
            StageOutputValue::Int64(_) => crate::scheme::ExpressionType::Int64,
            StageOutputValue::Float64(_) => crate::scheme::ExpressionType::Float64,
            StageOutputValue::String(_) => crate::scheme::ExpressionType::String,
        };
        assert_eq!(
            actual_type, expected.value_type,
            "operator returned a StageOutput field with the wrong value type"
        );
    }
}

/// Panics when an operator's visualization contribution violates its bound descriptor.
pub fn assert_visualization_contract(
    visualization: &Visualization,
    stage_id: &StageId,
    contract: &OutputContract,
    frame: &Frame,
) {
    match visualization {
        Visualization::None => assert!(
            contract.visualization.is_empty(),
            "operator omitted declared visualization primitives"
        ),
        Visualization::Primitives(primitives) => {
            assert!(
                !primitives.is_empty(),
                "empty primitives must be Visualization::None"
            );
            assert_eq!(
                primitives.len(),
                contract.visualization.len(),
                "operator returned the wrong visualization primitive count"
            );
            for (primitive, descriptor) in primitives.iter().zip(&contract.visualization) {
                assert_eq!(
                    &primitive.source_stage_id, stage_id,
                    "visualization primitive has the wrong source StageId"
                );
                assert_eq!(
                    descriptor.coordinate_system,
                    crate::inspection::result::VisualizationCoordinateSystem::FramePixelTopLeftV1,
                    "visualization descriptor uses the wrong coordinate system"
                );
                assert_eq!(
                    primitive.semantic, descriptor.semantic,
                    "visualization primitives are in the wrong semantic order"
                );
                assert_eq!(
                    primitive.geometry.kind(),
                    descriptor.geometry_kind,
                    "visualization primitive has the wrong geometry kind"
                );
                match &primitive.geometry {
                    VisualizationGeometry::PixelRect(rect) => {
                        assert_eq!(descriptor.max_elements, 1);
                        assert!(
                            crate::inspection::result::PixelRect::new(
                                rect.x(),
                                rect.y(),
                                rect.width(),
                                rect.height(),
                                frame
                            )
                            .is_some(),
                            "visualization rectangle is outside the bound Frame"
                        );
                    }
                    VisualizationGeometry::PixelPointSet(points) => {
                        assert!(
                            points.points().len() <= descriptor.max_elements,
                            "visualization point set exceeds descriptor maximum"
                        );
                        for point in points.points() {
                            assert!(
                                crate::inspection::result::PixelPoint::new(
                                    point.x(),
                                    point.y(),
                                    frame
                                )
                                .is_some(),
                                "visualization point is outside the bound Frame"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::StageOutputFieldId;
    use crate::inspection::result::StageOutputField;
    use crate::scheme::registry::{StageOutputFieldDescriptor, StageOutputType};

    fn contract() -> OutputContract {
        OutputContract {
            stage_output_type: StageOutputType("test.output.v1".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: crate::scheme::ExpressionType::Bool,
            }],
            decision_fields: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: vec![],
        }
    }

    #[test]
    fn valid_output_is_accepted() {
        let output = StageOutput {
            output_type: StageOutputType("test.output.v1".into()),
            fields: vec![StageOutputField {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value: StageOutputValue::Bool(true),
            }],
        };
        assert_output_contract(&output, &contract());
    }

    #[test]
    #[should_panic(expected = "wrong order")]
    fn wrong_field_is_a_contract_panic() {
        let output = StageOutput {
            output_type: StageOutputType("test.output.v1".into()),
            fields: vec![StageOutputField {
                field_id: StageOutputFieldId::new("other").unwrap(),
                value: StageOutputValue::Bool(true),
            }],
        };
        assert_output_contract(&output, &contract());
    }

    #[test]
    fn visualization_contract_checks_none_stage_order_type_max_and_frame() {
        use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};
        use crate::inspection::result::{
            PixelPoint, PixelPointSet, VisualizationCoordinateSystem, VisualizationGeometryKind,
            VisualizationPrimitive, VisualizationSemantic,
        };
        use crate::scheme::FiniteF64;
        use crate::scheme::registry::VisualizationDescriptor;
        let make_frame = |width, height| {
            Frame::new(
                FrameIdGenerator::new().next(),
                UtcTimestamp::new(0, 0).unwrap(),
                Rgb8Image::try_from_packed_bytes(
                    width,
                    height,
                    vec![0; width as usize * height as usize * 3],
                )
                .unwrap(),
            )
        };
        let large = make_frame(4, 4);
        let small = make_frame(2, 2);
        let stage = StageId::new("stage").unwrap();
        let point = PixelPoint::new(
            FiniteF64::new(3.0).unwrap(),
            FiniteF64::new(3.0).unwrap(),
            &large,
        )
        .unwrap();
        let primitive = |source_stage_id, semantic| VisualizationPrimitive {
            source_stage_id,
            semantic,
            geometry: VisualizationGeometry::PixelPointSet(
                PixelPointSet::new(vec![point]).unwrap(),
            ),
        };
        let mut bound = contract();
        bound.visualization = vec![VisualizationDescriptor {
            semantic: VisualizationSemantic::BestMatch,
            geometry_kind: VisualizationGeometryKind::PixelPointSet,
            coordinate_system: VisualizationCoordinateSystem::FramePixelTopLeftV1,
            max_elements: 1,
        }];
        let valid = Visualization::Primitives(vec![primitive(
            stage.clone(),
            VisualizationSemantic::BestMatch,
        )]);
        assert_visualization_contract(&valid, &stage, &bound, &large);
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(&Visualization::None, &stage, &bound, &large)
            })
            .is_err()
        );
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(
                    &Visualization::Primitives(vec![]),
                    &stage,
                    &bound,
                    &large,
                )
            })
            .is_err()
        );
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(&valid, &stage, &bound, &small)
            })
            .is_err()
        );
        let wrong_stage = Visualization::Primitives(vec![primitive(
            StageId::new("other").unwrap(),
            VisualizationSemantic::BestMatch,
        )]);
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(&wrong_stage, &stage, &bound, &large)
            })
            .is_err()
        );
        let wrong_order = Visualization::Primitives(vec![primitive(
            stage.clone(),
            VisualizationSemantic::ExpectedTemplate,
        )]);
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(&wrong_order, &stage, &bound, &large)
            })
            .is_err()
        );
        bound.visualization[0].max_elements = 0;
        assert!(
            std::panic::catch_unwind(|| {
                assert_visualization_contract(&valid, &stage, &bound, &large)
            })
            .is_err()
        );
    }
}
