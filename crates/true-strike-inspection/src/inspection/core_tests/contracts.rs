use super::*;

#[test]
fn visualization_contract_violations_panic_through_core_execution() {
    use crate::config::FiniteF64;
    use crate::inspection::result::{VisualizationCoordinateSystem, VisualizationGeometryKind};

    let large = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(2, 2, vec![0; 12]).unwrap(),
    );
    let finite = |value| FiniteF64::new(value).unwrap();
    let stage_id = StageId::new("visual").unwrap();
    let point = PixelPoint::new(finite(0.0), finite(0.0), &large).unwrap();
    let outside = PixelPoint::new(finite(1.0), finite(1.0), &large).unwrap();
    let primitive = |source: StageId, semantic, geometry| VisualizationPrimitive {
        source_stage_id: source,
        semantic,
        geometry,
    };
    let point_geometry =
        || VisualizationGeometry::PixelPointSet(PixelPointSet::new(vec![point]).unwrap());
    let descriptor = |semantic, geometry_kind, max_elements| VisualizationDescriptor {
        semantic,
        geometry_kind,
        coordinate_system: VisualizationCoordinateSystem::FramePixelTopLeftV1,
        max_elements,
    };
    let declared = descriptor(
        VisualizationSemantic::BestMatch,
        VisualizationGeometryKind::PixelPointSet,
        1,
    );
    let cases = vec![
        ("omitted", Visualization::None, vec![declared.clone()]),
        (
            "undeclared",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![],
        ),
        (
            "wrong-stage",
            Visualization::Primitives(vec![primitive(
                StageId::new("other").unwrap(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![declared.clone()],
        ),
        (
            "wrong-semantic",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::ExpectedTemplate,
                point_geometry(),
            )]),
            vec![declared.clone()],
        ),
        (
            "wrong-geometry",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                VisualizationGeometry::PixelRect(
                    PixelRect::new(finite(0.0), finite(0.0), finite(1.0), finite(1.0), &large)
                        .unwrap(),
                ),
            )]),
            vec![declared.clone()],
        ),
        (
            "over-capacity",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![descriptor(
                VisualizationSemantic::BestMatch,
                VisualizationGeometryKind::PixelPointSet,
                0,
            )],
        ),
        (
            "out-of-frame",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                VisualizationGeometry::PixelPointSet(PixelPointSet::new(vec![outside]).unwrap()),
            )]),
            vec![declared],
        ),
    ];
    for (name, visualization, descriptors) in cases {
        let mut contract = output_contract();
        contract.visualization = descriptors;
        let stage = ExecutableStage::synthetic(
            stage_id.clone(),
            name.into(),
            OperatorId::new("synthetic").unwrap(),
            contract,
            Arc::new(VisualizationViolationOperator { visualization }),
            vec![],
        );
        let plan = InspectionTaskPlan::synthetic(vec![stage], ExecutableDecisionRule::AlwaysPass);
        let (_, cancellation) = CancellationTrigger::new();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inspect(
                &frame(),
                &plan,
                &cancellation
            )))
            .is_err(),
            "{name} must panic through Core"
        );
    }
}

#[test]
fn identical_input_and_boundary_sequence_are_deterministic() {
    fn run() -> (InspectionCoreOutcome, Vec<&'static str>) {
        let log = Arc::new(Mutex::new(vec![]));
        let plan = InspectionTaskPlan::synthetic(
            vec![
                synthetic_stage(
                    "first",
                    "first",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "second",
                    "second",
                    SyntheticMode::Complete(false),
                    Arc::clone(&log),
                    Some((0, "first")),
                ),
            ],
            ExecutableDecisionRule::AlwaysFail,
        );
        let (_, cancellation) = CancellationTrigger::new();
        let outcome = inspect_with_boundary_hook(&frame(), &plan, &cancellation, |_| {});
        let observed = log.lock().unwrap().clone();
        (outcome, observed)
    }
    assert_eq!(run(), run());
}
