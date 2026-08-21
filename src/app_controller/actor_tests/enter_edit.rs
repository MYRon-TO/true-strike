        use super::*;

        pub(super) async fn enter(
            app: &AppControllerClient,
            path: &std::path::Path,
        ) -> ModeSessionId {
            match app.enter_edit_mode(path.into()).await {
                EnterEditModeResponse::EnteredEditMode(session) => session,
                response => panic!("unexpected response: {response:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn edit_entry_and_modify_use_complete_versioned_snapshots() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            let session = enter(&app.client, file.path()).await;
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.mode_session_id == session && edit.draft.draft_version == 0 && edit.draft.stages.is_empty()));
            assert_eq!(
                app.client
                    .modify_draft(9, DraftMutation::SetName("ignored".into()))
                    .await,
                ModifyDraftResponse::DraftVersionConflict {
                    expected: 9,
                    actual: 0
                }
            );
            assert_eq!(
                app.client
                    .modify_draft(0, DraftMutation::SetName("Edited".into()))
                    .await,
                ModifyDraftResponse::DraftModified(1)
            );
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.draft_version == 1 && edit.draft.name == "Edited"));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
