#[path = "support/channel.rs"]
mod channel;
#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{
            EnterEditModeResponse, EnterProductionModeResponse, InspectionScope,
            ModifyDraftResponse, ReturnHomeResponse, SaveDraftResponse,
            StartProductionInspectionResponse, StartTestInspectionResponse,
        },
        snapshot::Screen,
    },
    application::runtime::ApplicationPort,
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraOpenError, CapturedImage,
    },
    domain::{id::StageId, time::UtcClock},
    inspection::{
        message::InspectionKind,
        presentation::InspectionPresentationOutcome,
        result::{InspectionDecision, ScopeResult},
    },
    scheme::{DecisionRule, DraftMutation},
};
use true_strike_bin::test_support::start_application_with_camera_factory;

#[derive(Clone, Default)]
struct FrameLatch(Arc<(Mutex<bool>, Condvar)>);

impl FrameLatch {
    fn release(&self) {
        let (released, changed) = &*self.0;
        *released.lock().expect("frame latch poisoned") = true;
        changed.notify_all();
    }
}

struct FakeFactory(FrameLatch);

impl CameraDeviceFactory for FakeFactory {
    fn enumerate(&self) -> support::Enumeration {
        support::cameras()
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        Ok(Box::new(FakeCamera(self.0.clone())))
    }
}

struct FakeCamera(FrameLatch);

impl CameraDevice for FakeCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (released, changed) = &*self.0.0;
        let mut released = released.lock().expect("frame latch poisoned");
        while !*released {
            released = changed.wait(released).expect("frame latch poisoned");
        }
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 2,
            height: 2,
            pixels: vec![0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0],
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

async fn wait_for_presentation(application: &mut ApplicationPort, kind: InspectionKind) {
    loop {
        let observed = match &application.snapshots.borrow().screen {
            Screen::Edit(edit) => edit.presentation.as_ref(),
            Screen::Production(production) => production.presentation.as_ref(),
            Screen::Home | Screen::Unavailable => None,
        }
        .is_some_and(|presentation| presentation.metadata().inspection_kind() == kind);
        if observed {
            return;
        }
        application.snapshots.changed().await.unwrap();
    }
}

#[tokio::test]
async fn home_edit_unsaved_test_production_disk_save_reload_isolated_lifecycle() {
    let latch = FrameLatch::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(latch.clone()))).await;
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));

    let directory = support::temp_directory();
    let path = directory.path().join("application-lifecycle.json");
    support::write_utf8(
        &path,
        include_str!("../../../tests/fixtures/config/core_documented_v3.json"),
    )
    .unwrap();

    let edit_session = match application.client.enter_edit_mode(path.clone()).await {
        EnterEditModeResponse::EnteredEditMode(session) => session,
        response => panic!("unexpected edit entry: {response:?}"),
    };
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::SetStageDisplayName {
                    stage_id: StageId::new("color_check").unwrap(),
                    display_name: "Unsaved inspection stage".into(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert_eq!(
        application
            .client
            .modify_draft(1, DraftMutation::SetDecisionRule(DecisionRule::AlwaysPass))
            .await,
        ModifyDraftResponse::DraftModified(2)
    );

    channel::open_main(&application).await;
    latch.release();
    while application
        .latest_frame
        .latest(&channel::main_channel())
        .is_none()
    {
        tokio::task::yield_now().await;
    }
    let StartTestInspectionResponse::InspectionAccepted(test_metadata) = application
        .client
        .start_test_inspection(InspectionScope::Workpiece)
        .await
    else {
        panic!("test inspection must be accepted");
    };
    assert_eq!(test_metadata.mode_session_id(), edit_session);
    wait_for_presentation(&mut application, InspectionKind::Test).await;
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("Edit expected");
        };
        let presentation = edit.presentation.as_ref().unwrap();
        assert_eq!(presentation.metadata(), &test_metadata);
        assert_eq!(
            presentation.stage_identities()[0].display_name(),
            "Unsaved inspection stage"
        );
        let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
            panic!("completed test expected");
        };
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Pass)
        );
    }

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));
    let production_session = match application
        .client
        .enter_production_mode(
            path.clone(),
            channel::begin(
                &application,
                channel::PairingSource::Production(path.clone()),
            )
            .await,
            channel::main_binding()
                .into_iter()
                .map(Into::into)
                .collect(),
        )
        .await
    {
        EnterProductionModeResponse::EnteredProductionMode(session) => session,
        response => panic!("unexpected production entry: {response:?}"),
    };
    assert_ne!(production_session, edit_session);
    while application
        .latest_frame
        .latest(&channel::main_channel())
        .is_none()
    {
        tokio::task::yield_now().await;
    }
    let StartProductionInspectionResponse::InspectionAccepted(production_metadata) =
        application.client.start_production_inspection().await
    else {
        panic!("production inspection must be accepted");
    };
    assert_eq!(production_metadata.mode_session_id(), production_session);
    wait_for_presentation(&mut application, InspectionKind::Production).await;
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Production(production) = &snapshot.screen else {
            panic!("Production expected");
        };
        let presentation = production.presentation.as_ref().unwrap();
        assert_eq!(presentation.metadata(), &production_metadata);
        assert_eq!(
            presentation.stage_identities()[0].display_name(),
            "颜色检查阶段"
        );
        let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
            panic!("completed production result expected");
        };
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Fail)
        );
    }

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.client.enter_edit_mode(path.clone()).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::SetName("Persisted lifecycle scheme".into())
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved { revision: 2, .. }
    ));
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
        panic!("reloaded Edit expected");
    };
    assert_eq!(edit.draft.name, "Persisted lifecycle scheme");
    assert_eq!(edit.draft.revision, 2);
    drop(snapshot);

    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
