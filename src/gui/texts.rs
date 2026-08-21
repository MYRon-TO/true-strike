use super::*;

pub(super) fn camera_status_text(status: CameraStatus) -> &'static str {
    match status {
        CameraStatus::Starting => "Starting",
        CameraStatus::Capturing => "Capturing",
        CameraStatus::Stopping => "Stopping",
        CameraStatus::Stopped => "Stopped",
    }
}

pub(super) fn command_status_text(status: CommandStatus) -> &'static str {
    match status {
        CommandStatus::Idle => "Idle",
        CommandStatus::Executing { .. } => "Executing",
    }
}

pub(super) fn inspection_status_text(status: &InspectionStatus) -> &'static str {
    match status {
        InspectionStatus::Unavailable => "Unavailable",
        InspectionStatus::Idle => "Idle",
        InspectionStatus::Running(_) => "Running",
        InspectionStatus::Cancelling { .. } => "Cancelling",
        InspectionStatus::BusyWithPreviousSession { .. } => "Busy with previous session",
    }
}

pub(super) fn enter_edit_response_text(response: &EnterEditModeResponse) -> String {
    match response {
        EnterEditModeResponse::EnteredEditMode(_) => "Entered edit mode".into(),
        EnterEditModeResponse::ShuttingDown => "Shutting down".into(),
        EnterEditModeResponse::InvalidMode(_) => "InvalidMode: cannot enter edit mode".into(),
        EnterEditModeResponse::ConfigLoadFailed {
            phase, diagnostic, ..
        } => format!("ConfigLoadFailed ({phase:?}): {diagnostic}"),
        EnterEditModeResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
    }
}

pub(super) fn validate_response_text(response: &ValidateDraftResponse) -> String {
    match response {
        ValidateDraftResponse::DraftValid => "DraftValid".into(),
        ValidateDraftResponse::ShuttingDown => "Shutting down".into(),
        ValidateDraftResponse::InvalidMode(_) => "InvalidMode: draft validation unavailable".into(),
        ValidateDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
    }
}

pub(super) fn save_response_text(response: &SaveDraftResponse) -> String {
    match response {
        SaveDraftResponse::DraftSaved {
            revision,
            draft_version,
            ..
        } => format!("DraftSaved: revision {revision}, draft version {draft_version}"),
        SaveDraftResponse::ShuttingDown => "Shutting down".into(),
        SaveDraftResponse::InvalidMode(_) => "InvalidMode: draft save unavailable".into(),
        SaveDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
        SaveDraftResponse::ConfigSaveFailed {
            phase, diagnostic, ..
        } => format!("ConfigSaveFailed ({phase:?}): {diagnostic}"),
    }
}

pub(super) fn test_response_text(response: &StartTestInspectionResponse) -> String {
    match response {
        StartTestInspectionResponse::InspectionAccepted(_) => "Test inspection accepted".into(),
        StartTestInspectionResponse::ShuttingDown => "Shutting down".into(),
        StartTestInspectionResponse::InvalidMode(_) => {
            "InvalidMode: test inspection unavailable".into()
        }
        StartTestInspectionResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => format!(
            "ConfigInvalid at {:?} ({code}): {diagnostic}",
            edit::error_target(location)
        ),
        StartTestInspectionResponse::NoFrame => "NoFrame: no camera frame available".into(),
        StartTestInspectionResponse::Busy(_) => "Busy: inspection already active".into(),
    }
}

pub(super) fn enter_response_text(response: &EnterProductionModeResponse) -> String {
    match response {
        EnterProductionModeResponse::EnteredProductionMode(_) => "Entered production mode".into(),
        EnterProductionModeResponse::ShuttingDown => "Shutting down".into(),
        EnterProductionModeResponse::InvalidMode(_) => {
            "Invalid mode: cannot enter production".into()
        }
        EnterProductionModeResponse::ConfigLoadFailed {
            phase, diagnostic, ..
        } => {
            format!("ConfigLoadFailed ({phase:?}): {diagnostic}")
        }
        EnterProductionModeResponse::ConfigInvalid {
            code, diagnostic, ..
        } => {
            format!("ConfigInvalid ({code}): {diagnostic}")
        }
    }
}

pub(super) fn inspection_response_text(response: &StartProductionInspectionResponse) -> String {
    match response {
        StartProductionInspectionResponse::InspectionAccepted(_) => "Inspection accepted".into(),
        StartProductionInspectionResponse::ShuttingDown => "Shutting down".into(),
        StartProductionInspectionResponse::InvalidMode(_) => {
            "Invalid mode: production inspection unavailable".into()
        }
        StartProductionInspectionResponse::NoFrame => "NoFrame: no camera frame available".into(),
        StartProductionInspectionResponse::Busy(_) => "Busy: inspection already active".into(),
    }
}

pub(super) fn presentation_outcome_text(presentation: &InspectionPresentation) -> String {
    let kind = match edit::presentation_kind(presentation) {
        InspectionKind::Test => "Test",
        InspectionKind::Production => "Production",
    };
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.decision {
            InspectionDecision::Pass => format!(
                "{kind} result: Pass\nMeasurements: {:?}",
                output.measurements
            ),
            InspectionDecision::Fail => format!(
                "{kind} result: Fail\nMeasurements: {:?}\nDefects: {:?}",
                output.measurements, output.defects
            ),
        },
        InspectionPresentationOutcome::Failed(error) => {
            format!("{kind} execution error: {error:?}")
        }
    }
}

