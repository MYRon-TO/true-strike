use super::*;

#[test]
fn confirm_candidate_is_blocked_while_command_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        command_in_flight: true,
        ..Shell::default()
    });
}

#[test]
fn confirm_candidate_is_blocked_while_modify_observation_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        modify_observation: Some(ModifyObservation::start()),
        ..Shell::default()
    });
}

#[test]
fn late_candidate_after_local_cleanup_is_dropped_and_unlocks_edits() {
    let candidate = candidate();
    let weak_frame = Arc::downgrade(&candidate.source_frame);
    assert_late_response_unlocks(ExtractColorTargetResponse::Candidate(candidate));
    assert!(weak_frame.upgrade().is_none());
}

#[test]
fn late_failure_after_local_cleanup_unlocks_edits_without_retry_or_mutation() {
    assert_late_response_unlocks(ExtractColorTargetResponse::NoFrame);
}
