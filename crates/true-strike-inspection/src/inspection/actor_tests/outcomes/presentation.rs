use super::*;

#[tokio::test]
async fn completed_and_failed_present_exact_pinned_plan_identities_after_sources_are_destroyed() {
    for outcome in [completed(), failed()] {
        let (mut handle, mut outputs) = actor_with_outcome(outcome);
        let (submitted, mut source_config, mut source_names) =
            pinned_two_stage_request(ModeSessionIdGenerator::new().next());
        let frames = submitted.frame_set.clone();
        assert!(matches!(
            handle.client.submit(submitted).await,
            SubmitInspectionResponse::Accepted(_)
        ));

        source_config.channels.reverse();
        source_config.channels.clear();
        source_names.iter_mut().for_each(String::clear);
        drop(source_config);
        drop(source_names);

        handle
            .client
            .deliver_worker_output(outputs.recv().await.unwrap());
        let event = handle.events.recv().await.unwrap();
        let presentation = match event {
            InspectionEvent::InspectionCompleted { presentation }
            | InspectionEvent::InspectionFailed { presentation } => presentation,
            other => panic!("unexpected event: {other:?}"),
        };
        assert_eq!(presentation.metadata().frame_ids(), &frames.frame_ids());
        assert_eq!(presentation.frame_set(), &frames);
        let identities: Vec<_> = presentation
            .stage_identities()
            .iter()
            .map(|identity| {
                (
                    identity.channel_id().as_str(),
                    identity.stage_id().as_str(),
                    identity.display_name(),
                )
            })
            .collect();
        assert_eq!(
            identities,
            vec![
                ("right", "first", "Duplicate name"),
                ("left", "second", "Duplicate name")
            ]
        );
        handle.driver.abort();
    }
}

#[tokio::test]
async fn running_completed_and_failed_publish_presentation_after_idle() {
    for (outcome, completed_expected) in [(completed(), true), (failed(), false)] {
        let (mut handle, mut outputs) = actor_with_outcome(outcome);
        let metadata = match handle
            .client
            .submit(request(ModeSessionIdGenerator::new().next()))
            .await
        {
            SubmitInspectionResponse::Accepted(metadata) => metadata,
            other => panic!("unexpected response: {other:?}"),
        };
        handle
            .client
            .deliver_worker_output(outputs.recv().await.unwrap());
        let event = handle.events.recv().await.unwrap();
        assert_eq!(
            *handle.client.projection().borrow(),
            InspectionActorProjection::Idle
        );
        match event {
            InspectionEvent::InspectionCompleted { presentation } if completed_expected => {
                assert_eq!(presentation.metadata(), &metadata);
                assert_eq!(&presentation.frame_set().frame_ids(), metadata.frame_ids());
            }
            InspectionEvent::InspectionFailed { presentation } if !completed_expected => {
                assert_eq!(presentation.metadata(), &metadata);
                assert_eq!(&presentation.frame_set().frame_ids(), metadata.frame_ids());
            }
            other => panic!("unexpected event: {other:?}"),
        }
        handle.driver.abort();
    }
}
