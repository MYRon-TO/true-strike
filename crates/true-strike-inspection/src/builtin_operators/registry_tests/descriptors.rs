use super::*;

#[test]
fn duplicate_fields_invalid_types_and_incomplete_contracts_are_rejected() {
    let mut duplicate = full_descriptor("duplicate");
    duplicate
        .output_contract
        .stage_output_fields
        .push(duplicate.output_contract.stage_output_fields[0].clone());
    duplicate.config.stage_output_fields = duplicate.output_contract.stage_output_fields.clone();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![duplicate],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut invalid_type = full_descriptor("invalid_type");
    invalid_type.output_contract.stage_output_type = StageOutputType("Bad Type".into());
    invalid_type.config.stage_output_type = invalid_type.output_contract.stage_output_type.clone();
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

#[test]
#[should_panic(expected = "invalid editor display name")]
fn empty_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_empty");
    descriptor.config.editor_display_name = String::new();
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
#[should_panic(expected = "invalid editor display name")]
fn oversized_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_oversized");
    descriptor.config.editor_display_name = "x".repeat(129);
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
#[should_panic(expected = "invalid editor display name")]
fn control_character_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_control");
    descriptor.config.editor_display_name = "bad\nname".into();
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
fn visualization_descriptors_reject_duplicates_order_geometry_and_maxima() {
    use crate::execution_contracts::{
        VisualizationCoordinateSystem as Coordinate, VisualizationGeometryKind as Kind,
        VisualizationSemantic as Semantic,
    };
    let item = |semantic, geometry_kind, max_elements| VisualizationDescriptor {
        semantic,
        geometry_kind,
        coordinate_system: Coordinate::FramePixelTopLeftV1,
        max_elements,
    };
    let rejected = |visualization| {
        let mut descriptor = full_descriptor("visualization_test");
        descriptor.output_contract.visualization = visualization;
        std::panic::catch_unwind(|| {
            OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1))
        })
        .is_err()
    };
    assert!(rejected(vec![
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
    ]));
    assert!(rejected(vec![
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
        item(Semantic::ExpectedTemplate, Kind::PixelPointSet, 1),
    ]));
    assert!(rejected(vec![item(
        Semantic::SearchRegion,
        Kind::PixelPointSet,
        1
    )]));
    assert!(rejected(vec![item(
        Semantic::ExpectedTemplate,
        Kind::PixelPointSet,
        VisualizationDescriptor::MAX_POINT_ELEMENTS + 1,
    )]));

    let mut valid = full_descriptor("visualization_valid");
    valid.output_contract.visualization = vec![
        item(Semantic::SearchRegion, Kind::PixelRect, 1),
        item(Semantic::MissingTemplate, Kind::PixelPointSet, 0),
    ];
    OperatorRegistry::new(vec![valid], std::time::Duration::from_secs(1));
}

#[test]
fn formal_color_stays_empty_and_shape_declares_four_visualizations() {
    let registry = OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture());
    let mut descriptors = registry.descriptors();
    assert!(
        descriptors
            .next()
            .unwrap()
            .output_contract
            .visualization
            .is_empty()
    );
    assert_eq!(
        descriptors
            .next()
            .unwrap()
            .output_contract
            .visualization
            .len(),
        4
    );
    assert!(descriptors.next().is_none());
}
