    use super::*;

    #[test]
    fn projections_copy_only_committed_protocol_values() {
        assert_eq!(
            InspectionTaskState::Idle.projection(),
            InspectionActorProjection::Idle
        );
    }
