use super::outcomes::{actor_with_outcome, completed, failed};
use super::*;

#[tokio::test]
async fn return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome() {
    for reason in [CancellationReason::ReturnHome, CancellationReason::Shutdown] {
        for outcome in [completed(), failed(), InspectionCoreOutcome::Cancelled] {
            let (mut handle, mut outputs) = actor_with_outcome(outcome);
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };

            let shutdown_waiter = match reason {
                CancellationReason::ReturnHome => {
                    handle
                        .client
                        .cancel_for_session(CancelInspectionForSession {
                            mode_session_id: session,
                        });
                    None
                }
                CancellationReason::Shutdown => Some(tokio::spawn({
                    let client = handle.client.clone();
                    async move {
                        client
                            .cancel_current_for_shutdown(CancelCurrentForShutdown)
                            .await
                    }
                })),
                CancellationReason::Timeout => unreachable!(),
            };

            yield_until_projection(
                &handle.client,
                &InspectionActorProjection::Cancelling(metadata.clone(), reason),
            )
            .await;
            handle
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            yield_until_projection(&handle.client, &InspectionActorProjection::Idle).await;

            if let Some(waiter) = shutdown_waiter {
                assert_eq!(
                    waiter.await.unwrap(),
                    CancelCurrentForShutdownResponse::InspectionBecameIdle(Some(TerminatedTask {
                        inspection_id: metadata.inspection_id(),
                        fixed_cancellation_reason: reason,
                    }))
                );
            }
            assert!(
                handle.events.try_recv().is_err(),
                "ReturnHome and Shutdown cancellation must not publish a mode event"
            );
            handle.driver.abort();
        }
    }
}

#[tokio::test]
async fn running_cancelled_is_fatal_and_publishes_no_domain_event() {
    let (mut handle, mut outputs) = actor_with_outcome(InspectionCoreOutcome::Cancelled);
    assert!(matches!(
        handle
            .client
            .submit(request(ModeSessionIdGenerator::new().next()))
            .await,
        SubmitInspectionResponse::Accepted(_)
    ));
    handle
        .client
        .deliver_worker_output(outputs.recv().await.unwrap());

    let driver_result = handle.driver.await;
    assert!(
        driver_result.is_err_and(|error| error.is_panic()),
        "Running + Cancelled must terminate the actor fatally"
    );
    assert!(handle.events.try_recv().is_err());
}
