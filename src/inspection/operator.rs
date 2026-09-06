//! Compatibility exports for the neutral operator execution boundary.

pub use crate::execution_contracts::{
    ArtifactProvider, BoundPriorOutput, ExecutableOperator, OperatorExecutionContext,
    OperatorExecutionError, OperatorOutcome, assert_output_contract, assert_visualization_contract,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        frame::Frame,
        id::{StageId, StageOutputFieldId},
    };
    use crate::execution_contracts::{
        OutputContract, StageOutput, StageOutputValue, Visualization, VisualizationGeometry,
    };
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
