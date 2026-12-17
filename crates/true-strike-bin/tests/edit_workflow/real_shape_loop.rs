use super::*;

use true_strike::{
    app_controller::message::{
        ExtractShapeTemplateResponse, ShapeExtractionSource, ShapePreprocessing,
    },
    inspection::result::{Visualization, VisualizationSemantic},
    scheme::operators::{
        color_mean_match::NormalizedRoi,
        shape_template_match::authoring::{
            AuthoringValues, build_new_parameters, parse_authoring_parameters,
            replace_extracted_template,
        },
    },
    scheme::{InspectionSchemeConfig, StageConfig, encode},
    shape::{
        matching::MatchParameters,
        preprocess::{EdgeThresholds, ExtractionOutcome, extract_shape_template},
    },
};

#[tokio::test]
async fn real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract() {
    let gate = FrameGate::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("real-shape-loop.json");
    let registry =
        OperatorRegistry::formal(true_strike::config::INSPECTION_CANCELLATION_GRACE_PERIOD);
    let empty = InspectionSchemeConfig {
        scheme_id: true_strike::domain::id::SchemeId::new("real_shape_loop").unwrap(),
        revision: 1,
        name: "Real shape loop".into(),
        channels: vec![true_strike::scheme::ChannelConfig {
            channel_id: channel::main_channel(),
            display_name: "Main".into(),
            stages: vec![],
        }],
        decision_rule: DecisionRule::AlwaysPass,
    };
    std::fs::write(&path, encode(&empty, &registry).unwrap()).unwrap();

    assert!(matches!(
        application.client.enter_edit_mode(path.clone()).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    channel::open_main(&application).await;
    assert_eq!(
        application
            .client
            .extract_shape_template(
                0,
                ShapeExtractionSource::NewStage {
                    channel_id: channel::main_channel(),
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
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("edit expected")
        };
        assert_eq!(edit.draft.draft_version, 0);
        assert!(edit.draft.channels[0].stages.is_empty());
    }
    gate.publish();
    while application
        .latest_frame
        .latest(&channel::main_channel())
        .is_none()
    {
        tokio::task::yield_now().await;
    }

    let response = application
        .client
        .extract_shape_template(
            0,
            ShapeExtractionSource::NewStage {
                channel_id: channel::main_channel(),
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
    assert!((32..=8192).contains(&candidate.preview.edge_count));
    let ExtractionOutcome::Completed(initial_extraction) = extract_shape_template(
        &application
            .latest_frame
            .latest(&channel::main_channel())
            .unwrap(),
        candidate.search_roi,
        EdgeThresholds {
            low: candidate.preprocessing.low_threshold,
            high: candidate.preprocessing.high_threshold,
        },
        None,
    ) else {
        panic!("candidate template must be reproducible")
    };
    let initial_template = initial_extraction.template;
    let stage_id = StageId::new("extracted_shape").unwrap();
    let match_parameters = MatchParameters {
        maximum_translation_x_px: 11,
        maximum_translation_y_px: 12,
        maximum_rotation_deg: 7.0,
        maximum_match_distance: 4.5,
        minimum_edge_coverage: 0.72,
        maximum_missing_ratio: 0.18,
    };
    let initial_parameters = build_new_parameters(
        &initial_template,
        AuthoringValues {
            search_roi: candidate.search_roi,
            thresholds: EdgeThresholds {
                low: candidate.preprocessing.low_threshold,
                high: candidate.preprocessing.high_threshold,
            },
            match_parameters,
        },
    )
    .unwrap();
    assert_eq!(
        application
            .client
            .modify_draft(
                1,
                DraftMutation::InsertStage {
                    channel_id: channel::main_channel(),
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
        ModifyDraftResponse::DraftVersionConflict {
            expected: 1,
            actual: 0,
        }
    );
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("edit expected")
        };
        assert_eq!(edit.draft.draft_version, 0);
        assert!(edit.draft.channels[0].stages.is_empty());
    }
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::InsertStage {
                    channel_id: channel::main_channel(),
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

    let replacement_roi = NormalizedRoi {
        x: 0.2,
        y: 0.15,
        width: 0.6,
        height: 0.7,
    };
    let replacement_thresholds = EdgeThresholds { low: 96, high: 200 };
    let response = application
        .client
        .extract_shape_template(
            1,
            ShapeExtractionSource::ExistingStage {
                stage_id: stage_id.clone(),
                search_roi: replacement_roi,
                preprocessing: ShapePreprocessing {
                    low_threshold: replacement_thresholds.low,
                    high_threshold: replacement_thresholds.high,
                },
            },
        )
        .await;
    let ExtractShapeTemplateResponse::Candidate(replacement) = response else {
        panic!("real re-extraction did not produce candidate: {response:?}");
    };
    let ExtractionOutcome::Completed(replacement_extraction) = extract_shape_template(
        &application
            .latest_frame
            .latest(&channel::main_channel())
            .unwrap(),
        replacement.search_roi,
        EdgeThresholds {
            low: replacement.preprocessing.low_threshold,
            high: replacement.preprocessing.high_threshold,
        },
        None,
    ) else {
        panic!("replacement template must be reproducible")
    };
    let replacement_template = replacement_extraction.template;
    assert_ne!(replacement_template, initial_template);
    let edited_parameters = replace_extracted_template(
        &initial_parameters,
        replacement.search_roi,
        EdgeThresholds {
            low: replacement.preprocessing.low_threshold,
            high: replacement.preprocessing.high_threshold,
        },
        &replacement_template,
    )
    .unwrap();
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters: edited_parameters.clone(),
                },
            )
            .await,
        ModifyDraftResponse::DraftVersionConflict {
            expected: 0,
            actual: 1,
        }
    );
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("edit expected")
        };
        assert_eq!(edit.draft.draft_version, 1);
        assert_eq!(
            edit.draft.channels[0].stages[0].parameters,
            initial_parameters
        );
    }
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
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("edit expected")
        };
        assert_eq!(edit.draft.draft_version, 2);
        assert_eq!(edit.draft.channels[0].stages.len(), 1);
        let stage = &edit.draft.channels[0].stages[0];
        assert_eq!(stage.stage_id, stage_id);
        assert_eq!(stage.display_name, "Extracted shape");
        assert_eq!(stage.operator_id.as_str(), "shape_template_match");
        assert!(stage.enabled);
        let final_values = parse_authoring_parameters(&stage.parameters).unwrap();
        assert_eq!(final_values.search_roi, replacement_roi);
        assert_eq!(final_values.thresholds, replacement_thresholds);
        assert_eq!(final_values.template, replacement_template);
        assert_eq!(final_values.match_parameters, match_parameters);
    }

    assert!(matches!(
        application
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    loop {
        let complete = {
            let snapshot = application.snapshots.borrow();
            let Screen::Edit(edit) = &snapshot.screen else {
                panic!("edit expected")
            };
            edit.presentation.as_ref().is_some_and(|presentation| {
                if presentation
                    .frame_set()
                    .get(&channel::main_channel())
                    .unwrap()
                    .frame_id()
                    != presentation.metadata().frame_ids()[&channel::main_channel()]
                {
                    return false;
                }
                let InspectionPresentationOutcome::Completed(output) = presentation.outcome()
                else {
                    return false;
                };
                let Visualization::Primitives(primitives) = &output.channels[0].visualization
                else {
                    return false;
                };
                output.channels[0].stage_outputs.len() == 1
                    && output.channels[0].stage_outputs[0].stage_id == stage_id
                    && output.channels[0].measurements.len() == 6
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
    let saved_shape = parse_authoring_parameters(&saved.channels[0].stages[0].parameters).unwrap();
    assert_eq!(saved.channels[0].stages[0].stage_id, stage_id);
    assert_eq!(saved.channels[0].stages[0].display_name, "Extracted shape");
    assert_eq!(
        saved.channels[0].stages[0].operator_id.as_str(),
        "shape_template_match"
    );
    assert!(saved.channels[0].stages[0].enabled);
    assert_eq!(saved_shape.search_roi, replacement_roi);
    assert_eq!(saved_shape.thresholds, replacement_thresholds);
    assert_eq!(saved_shape.template, replacement_template);
    assert_eq!(saved_shape.match_parameters, match_parameters);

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
        edit.draft.channels[0].stages[0].operator_id.as_str(),
        "shape_template_match"
    );
    let reloaded =
        parse_authoring_parameters(&edit.draft.channels[0].stages[0].parameters).unwrap();
    assert_eq!(edit.draft.channels[0].stages[0].stage_id, stage_id);
    assert_eq!(
        edit.draft.channels[0].stages[0].display_name,
        "Extracted shape"
    );
    assert_eq!(
        edit.draft.channels[0].stages[0].operator_id.as_str(),
        "shape_template_match"
    );
    assert!(edit.draft.channels[0].stages[0].enabled);
    assert_eq!(reloaded.search_roi, replacement_roi);
    assert_eq!(reloaded.thresholds, replacement_thresholds);
    assert_eq!(reloaded.template, replacement_template);
    assert_eq!(reloaded.match_parameters, match_parameters);
    drop(snapshot);

    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
