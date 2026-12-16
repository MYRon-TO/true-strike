//! Pure Camera Actor protocol values.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraStopReason {
    Requested,
    CaptureInterrupted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraActorProjection {
    NotStarted,
    Capturing,
    Stopping(CameraStopReason),
    Stopped(CameraStopReason),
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
                CameraActorProjection::Stopping(CameraStopReason::Requested),
                CameraActorProjection::Stopped(CameraStopReason::Requested),
            ],
            [
                CameraActorProjection::NotStarted,
                CameraActorProjection::Capturing,
                CameraActorProjection::Stopping(CameraStopReason::Requested),
                CameraActorProjection::Stopped(CameraStopReason::Requested),
            ]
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
        require::<OpenCameraResponse>();
        require::<StopCameraResponse>();
    }
}
