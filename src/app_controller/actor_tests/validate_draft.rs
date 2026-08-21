        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn invalid_draft_can_be_repaired_and_saved_without_partial_commit() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            enter_edit::enter(&app.client, file.path()).await;
            let dangling = crate::scheme::DecisionRule::Expression(
                crate::scheme::Expression::StageOutputRef {
                    stage_id: crate::domain::id::StageId::new("missing").unwrap(),
                    field_id: crate::domain::id::DecisionFieldId::new("matched").unwrap(),
                },
            );
            assert_eq!(
                app.client
                    .modify_draft(0, DraftMutation::SetDecisionRule(dangling))
                    .await,
                ModifyDraftResponse::DraftModified(1)
            );
            assert!(matches!(
                app.client.validate_draft().await,
                ValidateDraftResponse::ConfigInvalid { .. }
            ));
            assert!(matches!(
                app.client.save_draft().await,
                SaveDraftResponse::ConfigInvalid { .. }
            ));
            assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.revision == 1 && edit.draft.draft_version == 1));
            assert_eq!(
                app.client
                    .modify_draft(
                        1,
                        DraftMutation::SetDecisionRule(crate::scheme::DecisionRule::AlwaysPass)
                    )
                    .await,
                ModifyDraftResponse::DraftModified(2)
            );
            assert_eq!(
                app.client.validate_draft().await,
                ValidateDraftResponse::DraftValid
            );
            assert!(matches!(
                app.client.save_draft().await,
                SaveDraftResponse::DraftSaved {
                    revision: 2,
                    draft_version: 3,
                    ..
                }
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
