use super::*;

use true_strike::{
    app_controller::message::{
        ExtractShapeTemplateResponse, ShapeExtractionSource, ShapePreprocessing,
    },
    inspection::result::{Visualization, VisualizationSemantic},
    scheme::operators::{
        color_mean_match::NormalizedRoi,
        shape_template_match::authoring::{
            AuthoringValues, build_new_parameters, edit_parameters, parse_authoring_parameters,
        },
    },
    scheme::{InspectionSchemeConfig, StageConfig, encode},
    shape::{matching::MatchParameters, preprocess::EdgeThresholds},
};

#[tokio::test]
async fn real_shape_extraction_insert_edit_test_save_and_reload_is_one_closed_loop() {
    let gate = FrameGate::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("real-shape-loop.json");
    let registry = OperatorRegistry::formal();
    let empty = InspectionSchemeConfig {
        scheme_id: true_strike::domain::id::SchemeId::new("real_shape_loop").unwrap(),
        revision: 1,
        name: "Real shape loop".into(),
        stages: vec![],
        decision_rule: DecisionRule::AlwaysPass,
    };
    std::fs::write(&path, encode(&empty, &registry).unwrap()).unwrap();

    assert!(matches!(
        application.client.enter_edit_mode(path.clone()).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    assert_eq!(
        application
            .client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    search_roi: NormalizedRoi {
                        x: 0.1,
                        y: 0.1,
                        width: 0.8,
                        height: 0.8,
                    },
                    preprocessing: ShapePreprocessing {
                        low_threshold: 112,
                        high_threshold: 224,
                    },
                },
            )
            .await,
        ExtractShapeTemplateResponse::NoFrame
    );
    gate.publish();
    while application.latest_frame.latest().is_none() {
        tokio::task::yield_now().await;
    }

    let response = application
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::NewStage {
                search_roi: NormalizedRoi {
                    x: 0.1,
                    y: 0.1,
                    width: 0.8,
                    height: 0.8,
                },
                preprocessing: ShapePreprocessing {
                    low_threshold: 112,
                    high_threshold: 224,
                },
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(candidate) = response else {
        panic!("real extraction did not produce candidate: {response:?}");
    };
    assert!((32..=8192).contains(&candidate.edge_count));
    let extracted_template = candidate.template.clone();
    let stage_id = StageId::new("extracted_shape").unwrap();
    let initial_parameters = build_new_parameters(
        &candidate.template,
        AuthoringValues {
            search_roi: candidate.search_roi,
            thresholds: EdgeThresholds {
                low: candidate.preprocessing.low_threshold,
                high: candidate.preprocessing.high_threshold,
            },
            match_parameters: MatchParameters::default(),
        },
    )
    .unwrap();
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::InsertStage {
                    before_stage_id: None,
                    stage: StageConfig {
                        stage_id: stage_id.clone(),
                        display_name: "Extracted shape".into(),
                        operator_id: OperatorId::new("shape_template_match").unwrap(),
                        enabled: true,
                        parameters: initial_parameters.clone(),
                    },
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    drop(candidate);

    let mut values = AuthoringValues {
        search_roi: parse_authoring_parameters(&initial_parameters)
            .unwrap()
            .search_roi,
        thresholds: EdgeThresholds {
            low: 112,
            high: 224,
        },
        match_parameters: MatchParameters::default(),
    };
    values.match_parameters.maximum_rotation_deg = 7.0;
    let edited_parameters = edit_parameters(&initial_parameters, values).unwrap();
    let edited = parse_authoring_parameters(&edited_parameters).unwrap();
    assert_eq!(edited.template, extracted_template);
    assert_eq!(edited.match_parameters.maximum_rotation_deg, 7.0);
    assert_eq!(
        application
            .client
            .modify_draft(
                1,
                DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters: edited_parameters.clone(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(2)
    );

    assert!(matches!(
        application.client.start_test_inspection().await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    loop {
        let complete = {
            let snapshot = application.snapshots.borrow();
            let Screen::Edit(edit) = &snapshot.screen else {
                panic!("edit expected")
            };
            edit.presentation.as_ref().is_some_and(|presentation| {
                if presentation.frame().frame_id() != presentation.metadata().frame_id() {
                    return false;
                }
                let InspectionPresentationOutcome::Completed(output) = presentation.outcome()
                else {
                    return false;
                };
                let Visualization::Primitives(primitives) = &output.visualization else {
                    return false;
                };
                output.stage_outputs.len() == 1
                    && output.stage_outputs[0].stage_id == stage_id
                    && output.measurements.len() == 6
                    && primitives.len() == 4
                    && [
                        VisualizationSemantic::SearchRegion,
                        VisualizationSemantic::ExpectedTemplate,
                        VisualizationSemantic::BestMatch,
                        VisualizationSemantic::MissingTemplate,
                    ]
                    .iter()
                    .all(|semantic| primitives.iter().any(|item| item.semantic == *semantic))
            })
        };
        if complete {
            break;
        }
        application.snapshots.changed().await.unwrap();
    }

    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved { revision: 2, .. }
    ));
    let saved = decode(&std::fs::read(&path).unwrap()).unwrap();
    validate_config(&saved, &registry).unwrap();
    let saved_shape = parse_authoring_parameters(&saved.stages[0].parameters).unwrap();
    assert_eq!(saved_shape.template, extracted_template);
    assert_eq!(saved_shape.match_parameters.maximum_rotation_deg, 7.0);

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.client.enter_edit_mode(path).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    let snapshot = application.snapshots.borrow();
    let Screen::Edit(edit) = &snapshot.screen else {
        panic!("edit expected after reload")
    };
    assert_eq!(
        edit.draft.stages[0].operator_id.as_str(),
        "shape_template_match"
    );
    let reloaded = parse_authoring_parameters(&edit.draft.stages[0].parameters).unwrap();
    assert_eq!(reloaded.template, extracted_template);
    assert_eq!(reloaded.match_parameters.maximum_rotation_deg, 7.0);
    drop(snapshot);

    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
