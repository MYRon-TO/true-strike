use std::sync::Arc;

use super::*;
use crate::test_support::ScenarioLauncher;
use crate::{
    app_controller::message::ColorTargetCandidate,
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator},
        time::UtcTimestamp,
    },
    scheme::NormalizedRoi,
};

fn candidate() -> ColorTargetCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
    ));
    ColorTargetCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            1,
            main_channel(),
            frame.frame_id(),
            crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
            Some(StageId::new("color").unwrap()),
        ),
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        frame,
        1.0,
        2.0,
        3.0,
        210.0,
        0.5,
        0.6,
        1,
    )
}

#[cfg(test)]
fn cleared_extracting_shell() -> Shell {
    let mut shell = Shell {
        command_in_flight: true,
        ..Shell::default()
    };
    assert!(
        shell
            .color_extraction
            .begin(StageId::new("color").unwrap(), 1)
    );
    shell.color_extraction = ColorExtractionState::Idle;
    shell
}

#[cfg(test)]
fn assert_late_response_unlocks(response: ExtractColorTargetResponse) {
    let mut shell = cleared_extracting_shell();
    let _ = update(&mut shell, Message::ColorTargetExtracted(response));
    assert!(!shell.command_in_flight);
    assert!(matches!(shell.color_extraction, ColorExtractionState::Idle));
    assert!(shell.modify_observation.is_none());

    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::TargetS, "0.75".into()),
    );
    assert_eq!(shell.insert_form.target_s, "0.75");
    assert!(!shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
}

#[cfg(test)]
fn assert_confirm_is_blocked_without_losing_candidate(mut shell: Shell) {
    let candidate = candidate();
    let source_frame = Arc::clone(&candidate.source_frame);
    shell.color_extraction = ColorExtractionState::Candidate(candidate);

    let task = update(&mut shell, Message::ConfirmColorTarget);

    assert_eq!(task.units(), 0);
    assert!(matches!(
        &shell.color_extraction,
        ColorExtractionState::Candidate(retained)
            if Arc::ptr_eq(&retained.source_frame, &source_frame)
    ));
    assert_eq!(
        shell.notice.as_deref(),
        Some("有其他命令正在处理，请稍后再应用候选")
    );
}

fn shape_template(seed: u16) -> crate::shape::template::ShapeTemplate {
    crate::shape::template::ShapeTemplate::new(
        640,
        432,
        (0..32)
            .map(|index| crate::shape::template::EdgePoint {
                x: index as u16,
                y: seed,
            })
            .collect(),
    )
    .unwrap()
}

fn shape_form() -> ShapeTemplateMatchForm {
    ShapeTemplateMatchForm {
        search_roi_x: "0.1".into(),
        search_roi_y: "0.2".into(),
        search_roi_width: "0.5".into(),
        search_roi_height: "0.6".into(),
        ..ShapeTemplateMatchForm::default()
    }
}

fn shape_candidate(
    existing: Option<StageId>,
) -> crate::app_controller::message::ShapeTemplateCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(2, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1280, 720, vec![9; 1280 * 720 * 3]).unwrap(),
    ));
    let thresholds = shape_form().authoring_values().unwrap().thresholds;
    let template = shape_template(0);
    let bounds = crate::application::authoring::PixelBounds {
        min_x: 0,
        min_y: 0,
        max_x: 31,
        max_y: 0,
    };
    crate::app_controller::message::ShapeTemplateCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            4,
            main_channel(),
            frame.frame_id(),
            crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
            existing,
        ),
        NormalizedRoi {
            x: 0.1,
            y: 0.2,
            width: 0.5,
            height: 0.6,
        },
        ShapePreprocessing {
            low_threshold: thresholds.low,
            high_threshold: thresholds.high,
        },
        crate::application::authoring::ShapeCandidatePreview {
            canonical_width: 640,
            canonical_height: 432,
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

fn install_live_frame(shell: &mut Shell) {
    let (writer, reader) = crate::frame_store::latest_frame_store();
    writer.publish(shape_candidate(None).source_frame);
    let runtime = shell.started.as_mut().unwrap();
    let camera = crate::app_controller::snapshot::CameraSessionStatus {
        device_id: "camera".into(),
        capture_id: reader.capture_id(),
        actor: CameraActorProjection::Capturing,
    };
    runtime
        .snapshot
        .camera_status
        .insert(main_channel(), camera);
    let mut store = crate::frame_store::ChannelFrameStore::default();
    store.commit([(main_channel(), reader)].into());
    frames::refresh_live(
        &mut shell.previews,
        &runtime.snapshot.camera_status,
        &store.reader(),
    );
}

#[cfg(test)]
type Input =
    iced::widget::text_input::State<<iced::Renderer as iced::advanced::text::Renderer>::Paragraph>;

#[cfg(test)]
pub(super) fn first_input(tree: &mut iced::advanced::widget::Tree) -> Option<&mut Input> {
    if tree.tag == iced::advanced::widget::tree::Tag::of::<Input>() {
        return Some(tree.state.downcast_mut());
    }
    tree.children.iter_mut().find_map(first_input)
}

fn shape_values() -> crate::scheme::operators::shape_template_match::authoring::AuthoringValues {
    shape_form().authoring_values().unwrap()
}

pub(super) fn draft_with_shape() -> crate::app_controller::snapshot::DraftConfigSnapshot {
    let mut values = shape_values();
    values.thresholds = crate::shape::preprocess::EdgeThresholds { low: 10, high: 20 };
    super::project_test_draft(crate::app_controller::snapshot::DraftConfigSnapshot {
        draft_content_id: Default::default(),
        editors: Default::default(),
        draft_version: 4,
        scheme_id: crate::domain::id::SchemeId::new("scheme").unwrap(),
        revision: 0,
        name: "draft".into(),
        channels: test_channels(vec![crate::scheme::StageConfig {
            stage_id: StageId::new("shape").unwrap(),
            display_name: "Original".into(),
            operator_id: crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
            enabled: false,
            parameters:
                crate::scheme::operators::shape_template_match::authoring::build_new_parameters(
                    shape_template(1),
                    values,
                )
                .unwrap(),
        }]),
        decision_rule: crate::scheme::DecisionRule::AlwaysPass,
    })
}

const VALID_EMPTY: &[u8] = br#"{
  "format_version": 3, "scheme_id": "empty", "revision": 1,
  "name": "Empty", "channels": [{"channel_id":"main","display_name":"Main","stages":[]}], "decision_rule": { "kind": "always_pass" }
}"#;

struct TestFile(std::path::PathBuf);

impl TestFile {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("true-strike-gui-{id}.json")))
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn dispatched_shell(
    launcher: &crate::test_support::ScenarioLauncher,
) -> (Shell, TestFile, crate::camera::fake::FakeBarrier) {
    let crate::test_support::CompositionFixture {
        application: mut started,
        camera_barrier: barrier,
    } = launcher().await;
    let file = TestFile::new();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    while started.snapshots.borrow().lifecycle != ApplicationLifecycle::Running {
        started.snapshots.changed().await.unwrap();
    }
    let response = started
        .client
        .enter_edit_mode(file.path().to_path_buf())
        .await;
    assert!(
        matches!(response, EnterEditModeResponse::EnteredEditMode(_)),
        "{response:?}"
    );
    let snapshot = started.snapshots.borrow().clone();
    let mut shell = Shell {
        edit_channel: Some(main_channel()),
        edit_session_id: match &snapshot.screen {
            Screen::Edit(screen) => Some(screen.mode_session_id),
            _ => None,
        },
        ..Shell::default()
    };
    shell
        .stage_selection
        .reconcile(&snapshot.screen, shell.edit_channel.as_ref());
    shell.edit_form = match &snapshot.screen {
        Screen::Edit(screen) => Some(EditFormState::from_snapshot(
            &screen.draft,
            shell.edit_channel.as_ref(),
        )),
        _ => panic!(),
    };
    shell.started = Some(GuiRuntime {
        client: started.client,
        snapshots: started.snapshots,
        latest_frame: started.latest_frame,
        _editor_catalog: started.editor_catalog,
        snapshot,
        _runtime: started.runtime,
    });
    (shell, file, barrier)
}

async fn cleanup_shell(mut shell: Shell, barrier: crate::camera::fake::FakeBarrier) {
    if let Some(runtime) = shell.started.take() {
        let client = runtime.client.clone();
        let shutdown = tokio::spawn(async move { client.shutdown().await });
        tokio::task::yield_now().await;
        barrier.release();
        let _ = shutdown.await;
        runtime._runtime.cleanup_for_test().await;
    }
}

pub async fn app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice(
    launcher: &crate::test_support::ScenarioLauncher,
) {
    let crate::test_support::CompositionFixture {
        application: mut started,
        camera_barrier: _camera_barrier,
    } = launcher().await;
    while started.snapshots.borrow().lifecycle != ApplicationLifecycle::Running {
        started.snapshots.changed().await.unwrap();
    }
    let file = TestFile::new();
    let channel = ChannelId::new("front").unwrap();
    std::fs::write(
        file.path(),
        update::update_session::blank_config_bytes(file.path(), &channel, "正面"),
    )
    .unwrap();
    let snapshot = started.snapshots.borrow().clone();
    let mut shell = Shell {
        candidate_path: Some(file.path().to_path_buf()),
        started: Some(GuiRuntime {
            client: started.client,
            snapshots: started.snapshots,
            latest_frame: started.latest_frame,
            _editor_catalog: started.editor_catalog,
            snapshot,
            _runtime: started.runtime,
        }),
        ..Shell::default()
    };

    let production = update(&mut shell, Message::EnterProduction);
    assert_eq!(production.units(), 0);
    assert_eq!(shell.notice.as_deref(), Some("请为全部通道选择摄像头"));
    assert!(!shell.command_in_flight);

    let edit = update(&mut shell, Message::EnterEdit);
    assert_eq!(edit.units(), 1, "offline editing requires no camera");
    assert!(shell.command_in_flight);
    drop(edit);

    // Exercise the application boundary and deliver the snapshot before the reply.
    let generation = shell.devices.generation;
    let client = shell.started.as_ref().unwrap().client.clone();
    let response = client.enter_edit_mode(file.path().to_path_buf()).await;
    assert!(matches!(
        response,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    let _ = update(&mut shell, Message::Refresh);
    assert!(shell.command_in_flight);
    let _ = update(&mut shell, Message::EnteredEdit(generation, response));
    assert!(!shell.command_in_flight);
    let snapshot = &shell.started.as_ref().unwrap().snapshot;
    assert!(snapshot.camera_status.is_empty());
    let Screen::Edit(screen) = &snapshot.screen else {
        panic!("offline edit expected")
    };
    assert_eq!(screen.draft.channels.len(), 1);
    assert_eq!(screen.draft.channels[0].channel_id, channel);
    assert_eq!(client.return_home().await, ReturnHomeResponse::ReturnedHome);
    let runtime = shell.started.take().unwrap();
    runtime._runtime.cleanup_for_test().await;
}

pub use dispatch::{
    color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id,
    confirm_shape_candidate_message_dispatches_exactly_one_mutation_task,
    existing_shape_roi_messages_dispatch_to_local_form_without_mutation,
    new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything,
};
pub use forms::{
    begin_new_shape_resets_stale_existing_values_once_to_production_defaults,
    cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure,
    cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore,
    cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance,
    new_color_candidate_is_applied_only_to_the_insert_form,
};

#[cfg(test)]
mod color_extraction;
#[cfg(test)]
mod decision;
mod dispatch;
#[cfg(test)]
mod edit_channels;
mod forms;
#[cfg(test)]
mod home_camera;
#[cfg(test)]
mod observation_tests;
#[cfg(test)]
mod shape_confirm;
#[cfg(test)]
mod shape_edit;
#[cfg(test)]
mod stages;
