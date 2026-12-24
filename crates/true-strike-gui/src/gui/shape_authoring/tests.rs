use std::{path::PathBuf, sync::Arc};

use super::*;
use crate::{
    app_controller::{message::ShapePreprocessing, snapshot::DraftConfigSnapshot},
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator, OperatorId, SchemeId},
        time::UtcTimestamp,
    },
    scheme::{DecisionRule, NormalizedRoi, ParameterValue, StageConfig},
    shape::template::{EdgePoint, ShapeTemplate},
};

fn roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.1,
        y: 0.1,
        width: 0.8,
        height: 0.8,
    }
}
fn preprocessing() -> ShapePreprocessing {
    ShapePreprocessing {
        low_threshold: 10,
        high_threshold: 20,
    }
}
fn source(stage: Option<StageId>) -> ShapeExtractionSource {
    match stage {
        Some(stage_id) => ShapeExtractionSource::ExistingStage {
            stage_id,
            search_roi: roi(),
            preprocessing: preprocessing(),
        },
        None => ShapeExtractionSource::NewStage {
            channel_id: crate::gui::main_channel(),
            search_roi: roi(),
            preprocessing: preprocessing(),
        },
    }
}
fn candidate(
    session: ModeSessionId,
    version: u64,
    stage: Option<StageId>,
) -> ShapeTemplateCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(8, 8, vec![0; 192]).unwrap(),
    ));
    let points = (0..32)
        .map(|i| EdgePoint {
            x: (i % 8) as u16,
            y: (i / 8) as u16,
        })
        .collect();
    let template = ShapeTemplate::new(8, 8, points).unwrap();
    let bounds = crate::application::authoring::PixelBounds {
        min_x: 0,
        min_y: 0,
        max_x: 7,
        max_y: 3,
    };
    ShapeTemplateCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            session,
            version,
            crate::gui::main_channel(),
            frame.frame_id(),
            crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
            stage,
        ),
        roi(),
        preprocessing(),
        crate::application::authoring::ShapeCandidatePreview {
            canonical_width: 8,
            canonical_height: 8,
            edge_points: template
                .edge_points()
                .iter()
                .map(|p| crate::application::authoring::PixelPoint {
                    x: u32::from(p.x),
                    y: u32::from(p.y),
                })
                .collect(),
            bounds,
            edge_count: 32,
            edge_density: 0.5,
            raw_edge_count: 40,
            border_filtered_edge_count: 8,
            border_filtered_edge_ratio: 0.2,
        },
        frame,
        template,
    )
}
fn screen(
    session: ModeSessionId,
    version: u64,
    stage: Option<(&StageId, &str)>,
) -> EditScreenSnapshot {
    EditScreenSnapshot {
        mode_session_id: session,
        config_path: PathBuf::from("draft.json"),
        draft: DraftConfigSnapshot {
            draft_content_id: Default::default(),
            editors: stage
                .into_iter()
                .filter(|(_, operator)| *operator == SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
                .map(|(id, _)| {
                    let values = crate::gui::form::ShapeTemplateMatchForm {
                        search_roi_x: "0".into(),
                        search_roi_y: "0".into(),
                        search_roi_width: "1".into(),
                        search_roi_height: "1".into(),
                        ..Default::default()
                    }
                    .edit_values()
                    .unwrap();
                    (
                        id.clone(),
                        crate::application::editing::EditorValues::Shape(
                            values,
                            crate::application::editing::ShapeTemplateSummary {
                                canonical_width: 1280,
                                canonical_height: 720,
                                edge_count: 32,
                            },
                        ),
                    )
                })
                .collect(),
            draft_version: version,
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 0,
            name: "draft".into(),
            channels: crate::gui::test_channels(
                stage
                    .into_iter()
                    .map(|(id, operator)| StageConfig {
                        stage_id: id.clone(),
                        display_name: "Shape".into(),
                        operator_id: OperatorId::new(operator).unwrap(),
                        enabled: true,
                        parameters: ParameterValue::Object(vec![]),
                    })
                    .collect(),
            ),
            decision_rule: DecisionRule::AlwaysPass,
        },
        latest_accepted: None,
        presentation_source: None,
        presentation: None,
    }
}

#[test]
fn new_stage_legal_path_rejects_every_duplicate_and_selects_only_after_observation() {
    let session = ModeSessionIdGenerator::new().next();
    let mut state = ShapeAuthoringState::default();
    assert!(state.begin_new_roi(session, 4, false));
    assert!(!state.begin_new_roi(session, 4, false));
    let generation = state
        .begin_extraction(session, 4, source(None), false)
        .unwrap();
    assert!(state.is_busy());
    assert!(
        state
            .begin_extraction(session, 4, source(None), false)
            .is_none()
    );
    assert!(state.receive(generation, candidate(session, 4, None)));
    assert!(!state.receive(generation, candidate(session, 4, None)));
    let inserted = StageId::new("shape_new").unwrap();
    assert!(state.begin_apply_insert(inserted.clone()));
    assert!(!state.begin_apply_insert(inserted.clone()));
    assert_eq!(state.observe_snapshot(5), None);
    assert_eq!(
        state.observe_modify_response(&ModifyDraftResponse::DraftModified(5)),
        ModifyOutcome::PendingOrComplete(true)
    );
    assert_eq!(state.observe_snapshot(5), Some(inserted));
    assert!(!state.is_active());
}

#[test]
fn cancellation_invalidates_generation_and_late_or_mismatched_candidates_are_dropped() {
    let sessions = ModeSessionIdGenerator::new();
    let session = sessions.next();
    let other = sessions.next();
    let mut state = ShapeAuthoringState::default();
    assert!(state.begin_new_roi(session, 2, false));
    let old = state
        .begin_extraction(session, 2, source(None), false)
        .unwrap();
    assert!(state.cancel());
    assert!(!state.receive(old, candidate(session, 2, None)));
    assert!(state.begin_new_roi(session, 2, false));
    let current = state
        .begin_extraction(session, 2, source(None), false)
        .unwrap();
    assert!(!state.receive(current, candidate(other, 2, None)));
    assert!(!state.receive(current, candidate(session, 3, None)));
    assert!(state.receive(current, candidate(session, 2, None)));
}

#[test]
fn replacement_requires_matching_stage_and_modify_failure_does_not_retry() {
    let session = ModeSessionIdGenerator::new().next();
    let stage = StageId::new("shape").unwrap();
    let mut state = ShapeAuthoringState::default();
    let generation = state
        .begin_extraction(session, 7, source(Some(stage.clone())), false)
        .unwrap();
    assert!(state.receive(generation, candidate(session, 7, Some(stage.clone()))));
    assert!(!state.begin_apply_insert(StageId::new("wrong").unwrap()));
    assert!(state.begin_apply_replacement());
    assert!(!state.begin_apply_replacement());
    let failure = ModifyDraftResponse::DraftVersionConflict {
        expected: 7,
        actual: 8,
    };
    assert!(matches!(
        state.observe_modify_response(&failure),
        ModifyOutcome::Failed(_)
    ));
    assert!(!state.is_active());
}

#[test]
fn new_extraction_failure_restores_retry_context_and_rejects_late_generation() {
    let session = ModeSessionIdGenerator::new().next();
    let mut state = ShapeAuthoringState::default();
    assert!(state.begin_new_roi(session, 7, false));
    let failed = state
        .begin_extraction(session, 7, source(None), false)
        .unwrap();
    state.extraction_failed(failed);
    assert!(matches!(
        state,
        ShapeAuthoringState::SelectingNewStageRoi { .. }
    ));
    assert!(!state.receive(failed, candidate(session, 7, None)));
    assert!(
        state
            .begin_extraction(session, 7, source(None), false)
            .is_some()
    );
}

#[test]
fn new_insert_failure_restores_candidate_for_explicit_retry_or_cancel() {
    let session = ModeSessionIdGenerator::new().next();
    let mut state = ShapeAuthoringState::default();
    assert!(state.begin_new_roi(session, 7, false));
    let generation = state
        .begin_extraction(session, 7, source(None), false)
        .unwrap();
    assert!(state.receive(generation, candidate(session, 7, None)));
    assert!(state.begin_apply_insert(StageId::new("shape_new").unwrap()));
    let failure = ModifyDraftResponse::DraftVersionConflict {
        expected: 7,
        actual: 8,
    };
    assert!(matches!(
        state.observe_modify_response(&failure),
        ModifyOutcome::Failed(_)
    ));
    assert!(matches!(
        state,
        ShapeAuthoringState::CandidatePreview { .. }
    ));
    assert!(state.candidate().is_some());
    assert!(state.begin_apply_insert(StageId::new("shape_retry").unwrap()));
    let _ = state.observe_modify_response(&failure);
    assert!(state.cancel());
    assert!(!state.is_active());
}

#[test]
fn reconcile_clears_all_authority_and_preview_mismatches_but_latest_frame_is_irrelevant() {
    let sessions = ModeSessionIdGenerator::new();
    let session = sessions.next();
    let stage = StageId::new("shape").unwrap();
    for mismatch in [
        "session",
        "version",
        "selection",
        "operator",
        "size",
        "mode",
    ] {
        let mut state = ShapeAuthoringState::default();
        let generation = state
            .begin_extraction(session, 3, source(Some(stage.clone())), false)
            .unwrap();
        assert!(state.receive(generation, candidate(session, 3, Some(stage.clone()))));
        let other_session = sessions.next();
        let bad_stage = StageId::new("other").unwrap();
        let screen_value;
        let (screen_ref, selected, size) = match mismatch {
            "session" => {
                screen_value = screen(
                    other_session,
                    3,
                    Some((&stage, SHAPE_TEMPLATE_MATCH_OPERATOR_ID)),
                );
                (Some(&screen_value), Some(&stage), Some((8, 8)))
            }
            "version" => {
                screen_value = screen(session, 4, Some((&stage, SHAPE_TEMPLATE_MATCH_OPERATOR_ID)));
                (Some(&screen_value), Some(&stage), Some((8, 8)))
            }
            "selection" => {
                screen_value = screen(session, 3, Some((&stage, SHAPE_TEMPLATE_MATCH_OPERATOR_ID)));
                (Some(&screen_value), Some(&bad_stage), Some((8, 8)))
            }
            "operator" => {
                screen_value = screen(session, 3, Some((&stage, "color_mean_match")));
                (Some(&screen_value), Some(&stage), Some((8, 8)))
            }
            "size" => {
                screen_value = screen(session, 3, Some((&stage, SHAPE_TEMPLATE_MATCH_OPERATOR_ID)));
                (Some(&screen_value), Some(&stage), Some((9, 8)))
            }
            _ => (None, None, None),
        };
        state.reconcile(screen_ref, selected, size);
        assert!(!state.is_active(), "{mismatch}");
    }
    let mut valid = ShapeAuthoringState::default();
    let generation = valid
        .begin_extraction(session, 3, source(Some(stage.clone())), false)
        .unwrap();
    assert!(valid.receive(generation, candidate(session, 3, Some(stage.clone()))));
    valid.reconcile(
        Some(&screen(
            session,
            3,
            Some((&stage, SHAPE_TEMPLATE_MATCH_OPERATOR_ID)),
        )),
        Some(&stage),
        Some((8, 8)),
    );
    assert!(valid.is_active());
}

#[test]
fn shape_and_color_are_mutually_exclusive_and_clear_releases_every_phase() {
    let session = ModeSessionIdGenerator::new().next();
    let mut state = ShapeAuthoringState::default();
    assert!(!state.begin_new_roi(session, 1, true));
    assert!(state.begin_new_roi(session, 1, false));
    state.clear();
    assert!(!state.is_active());
    assert!(state.begin_new_roi(session, 1, false));
    let generation = state
        .begin_extraction(session, 1, source(None), false)
        .unwrap();
    assert!(state.receive(generation, candidate(session, 1, None)));
    state.clear();
    assert!(!state.is_active());
}
