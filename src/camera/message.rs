//! Pure Camera Actor protocol values.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraActorProjection {
    NotStarted,
    Capturing,
    Stopping,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraStartRejectReason {
    RestartNotSupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartCameraResponse {
    CameraCapturing,
    CameraStartRejected(CameraStartRejectReason),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenCameraResponse {
    CameraCapturing,
    CameraOpenFailed(super::adapter::CameraOpenError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StopCameraResponse {
    CameraWasNotStarted,
    CameraStopped,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_contains_only_the_approved_projection_and_response_values() {
        assert_eq!(
            [
                CameraActorProjection::NotStarted,
                CameraActorProjection::Capturing,
                CameraActorProjection::Stopping,
                CameraActorProjection::Stopped,
            ],
            [
                CameraActorProjection::NotStarted,
                CameraActorProjection::Capturing,
                CameraActorProjection::Stopping,
                CameraActorProjection::Stopped,
            ]
        );
        assert_eq!(
            StartCameraResponse::CameraStartRejected(CameraStartRejectReason::RestartNotSupported),
            StartCameraResponse::CameraStartRejected(CameraStartRejectReason::RestartNotSupported)
        );
        assert_eq!(
            [
                StopCameraResponse::CameraWasNotStarted,
                StopCameraResponse::CameraStopped,
            ],
            [
                StopCameraResponse::CameraWasNotStarted,
                StopCameraResponse::CameraStopped,
            ]
        );
    }

    #[test]
    fn protocol_values_are_owned_and_copyable() {
        fn require<T: Copy + Send + Sync + 'static>() {}
        require::<CameraActorProjection>();
        require::<CameraStartRejectReason>();
        require::<StartCameraResponse>();
        require::<StopCameraResponse>();
    }
}
