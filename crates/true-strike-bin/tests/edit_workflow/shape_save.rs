use super::*;

use true_strike::{
    app_controller::message::{EnterProductionModeResponse, StartProductionInspectionResponse},
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, SchemeId},
        time::UtcTimestamp,
    },
    scheme::{FiniteF64, InspectionSchemeConfig, ParameterValue, StageConfig, encode},
};

fn shape_config() -> InspectionSchemeConfig {
    use true_strike::scheme::operators::color_mean_match::NormalizedRoi;
    use true_strike::shape::preprocess::{
        EdgeThresholds, ExtractionOutcome, extract_shape_template,
    };

    let image = support::rgb_by_coordinate(1280, 720, |x, y| {
        if (400..800).contains(&x) && (200..500).contains(&y) {
            [255, 255, 255]
        } else {
            [0, 0, 0]
        }
    });
    let frame = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(image.width, image.height, image.pixels).unwrap(),
    );
    let ExtractionOutcome::Completed(template) = extract_shape_template(
        &frame,
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        EdgeThresholds::default(),
        None,
    ) else {
        panic!("deterministic template extraction must complete")
    };
    let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
    let stage = StageConfig {
        stage_id: StageId::new("shape").unwrap(),
        display_name: "Shape".into(),
        operator_id: OperatorId::new("shape_template_match").unwrap(),
        enabled: true,
        parameters: ParameterValue::Object(vec![
            (
                "search_roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), f(0.0)),
                    ("y".into(), f(0.0)),
                    ("width".into(), f(1.0)),
                    ("height".into(), f(1.0)),
                ]),
            ),
            (
                "template".into(),
                true_strike::scheme::operators::shape_template_match::encode_template_parameter(
                    &template.template,
                )
                .unwrap(),
            ),
            ("low_threshold".into(), ParameterValue::Int64(112)),
            ("high_threshold".into(), ParameterValue::Int64(224)),
            ("maximum_translation_x_px".into(), ParameterValue::Int64(15)),
            ("maximum_translation_y_px".into(), ParameterValue::Int64(15)),
            ("maximum_rotation_deg".into(), f(5.0)),
            ("maximum_match_distance".into(), f(3.0)),
            ("minimum_edge_coverage".into(), f(0.77)),
            ("maximum_missing_ratio".into(), f(0.23)),
        ]),
    };
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("shape_workflow").unwrap(),
        revision: 1,
        name: "Shape workflow".into(),
        channels: vec![true_strike::scheme::ChannelConfig {
            channel_id: channel::main_channel(),
            display_name: "Main".into(),
            stages: vec![stage],
        }],
        decision_rule: DecisionRule::Expression(Expression::StageOutputRef {
            stage_id: StageId::new("shape").unwrap(),
            field_id: DecisionFieldId::new("matched").unwrap(),
        }),
    }
}

async fn wait_decision(
    application: &mut true_strike::application::runtime::ApplicationPort,
) -> InspectionDecision {
    loop {
        let decision = match &application.snapshots.borrow().screen {
            Screen::Edit(edit) => edit.presentation.as_ref(),
            Screen::Production(production) => production.presentation.as_ref(),
            Screen::Home | Screen::Unavailable => None,
        }
        .and_then(|presentation| match presentation.outcome() {
            InspectionPresentationOutcome::Completed(output) => match output.scope_result {
                ScopeResult::Workpiece(decision) => Some(decision),
                ScopeResult::ChannelTest => panic!("workpiece result expected"),
            },
            _ => None,
        });
        if let Some(decision) = decision {
            return decision;
        }
        application.snapshots.changed().await.unwrap();
    }
}

#[tokio::test]
async fn shape_save_reload_test_and_production_preserve_template_and_plan_gate() {
    let gate = FrameGate::default();
    let mut capture_entries = gate.capture_entries();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("shape.json");
    let original = shape_config();
    let registry =
        OperatorRegistry::formal(true_strike::config::INSPECTION_CANCELLATION_GRACE_PERIOD);
    std::fs::write(&path, encode(&original, &registry).unwrap()).unwrap();

    assert!(matches!(
        application.client.enter_edit_mode(path.clone()).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    channel::open_main(&application).await;
    gate.publish();
    capture_entries
        .wait_for(|entries| *entries >= 2)
        .await
        .expect("capture receipt sender closed before first frame was processed");
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_some()
    );

    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved { revision: 2, .. }
    ));
    let committed = decode(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        committed.channels[0].stages[0].parameters,
        original.channels[0].stages[0].parameters
    );

    assert!(matches!(
        application
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    let test_decision = wait_decision(&mut application).await;
    let draft_version = match &application.snapshots.borrow().screen {
        Screen::Edit(edit) => edit.draft.draft_version,
        _ => panic!("edit screen expected"),
    };

    let committed_bytes = std::fs::read(&path).unwrap();
    assert!(matches!(
        application
            .client
            .modify_draft(
                draft_version,
                DraftMutation::SetStageEnabled {
                    stage_id: StageId::new("shape").unwrap(),
                    enabled: false,
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(version) if version == draft_version + 1
    ));
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::ConfigInvalid { .. }
    ));
    assert_eq!(std::fs::read(&path).unwrap(), committed_bytes);

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    let previous_entries = *capture_entries.borrow_and_update();
    assert!(matches!(
        application
            .client
            .enter_production_mode(
                path.clone(),
                channel::begin(
                    &application,
                    channel::PairingSource::Production(path.clone())
                )
                .await,
                channel::main_binding()
                    .into_iter()
                    .map(Into::into)
                    .collect()
            )
            .await,
        EnterProductionModeResponse::EnteredProductionMode(_)
    ));
    let processed_entry = previous_entries
        .checked_add(2)
        .expect("capture entry count exhausted");
    capture_entries
        .wait_for(|entries| *entries >= processed_entry)
        .await
        .expect("capture receipt sender closed before production frame was processed");
    assert!(
        application
            .latest_frame
            .latest(&channel::main_channel())
            .is_some()
    );
    assert!(matches!(
        application.client.start_production_inspection().await,
        StartProductionInspectionResponse::InspectionAccepted(_)
    ));
    let production_decision = wait_decision(&mut application).await;
    assert_eq!(production_decision, test_decision);

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
