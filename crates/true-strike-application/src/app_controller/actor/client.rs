//! Command mailbox protocol: client handle and the command/response message types.

use super::*;

pub(super) enum Command {
    ConfirmColorForInsert {
        request: crate::application::authoring::ConfirmAuthoring,
        respond: oneshot::Sender<crate::application::editing::ConfirmColorFormResponse>,
    },
    EditDraft {
        expected_draft_version: u64,
        request: crate::application::editing::EditRequest,
        respond: oneshot::Sender<ModifyDraftResponse>,
    },
    CancelAuthoring {
        request: crate::application::authoring::CancelAuthoring,
        respond: oneshot::Sender<bool>,
    },
    EnumerateCameraDevices(oneshot::Sender<EnumerateCameraDevicesResponse>),
    EnterEditMode {
        path: PathBuf,
        camera_device_id: String,
        respond: oneshot::Sender<EnterEditModeResponse>,
    },
    EnterProductionMode {
        path: PathBuf,
        camera_device_id: String,
        respond: oneshot::Sender<EnterProductionModeResponse>,
    },
    ModifyDraft {
        expected_draft_version: u64,
        mutation: DraftMutation,
        respond: oneshot::Sender<ModifyDraftResponse>,
    },
    ExtractColorTarget {
        expected_draft_version: u64,
        source: ColorExtractionSource,
        respond: oneshot::Sender<ExtractColorTargetResponse>,
    },
    ExtractShapeTemplate {
        expected_draft_version: u64,
        source: ShapeExtractionSource,
        respond: oneshot::Sender<ExtractShapeTemplateResponse>,
    },
    ValidateDraft(oneshot::Sender<ValidateDraftResponse>),
    SaveDraft(oneshot::Sender<SaveDraftResponse>),
    StartTestInspection(oneshot::Sender<StartTestInspectionResponse>),
    StartProductionInspection(oneshot::Sender<StartProductionInspectionResponse>),
    ReturnHome(oneshot::Sender<ReturnHomeResponse>),
    Shutdown(oneshot::Sender<ShutdownCompleted>),
}

pub(super) enum InternalMessage {
    CameraDevicesEnumerated {
        command_seq: CommandSeq,
        result: Result<
            Vec<crate::camera::adapter::CameraDeviceSummary>,
            crate::camera::adapter::CameraEnumerationError,
        >,
    },
    EditPrepared {
        command_seq: CommandSeq,
        result: Result<PreparedEditMode, ModePreparationError>,
    },
    ProductionPrepared {
        command_seq: CommandSeq,
        result: Result<PreparedProductionMode, ModePreparationError>,
    },
    DraftValidated {
        command_seq: CommandSeq,
        result: Result<(), AppCommandError>,
    },
    DraftSaved {
        command_seq: CommandSeq,
        result: Result<(), AppCommandError>,
    },
    TestPlanBuilt {
        command_seq: CommandSeq,
        result: Result<Arc<crate::inspection_plan::InspectionPlan>, AppCommandError>,
    },
    ColorTargetExtracted {
        command_seq: CommandSeq,
        result: crate::application::authoring::ColorAuthoringResult,
    },
    ShapeTemplateExtracted {
        command_seq: CommandSeq,
        result: crate::application::authoring::ShapeAuthoringResult,
    },
    CameraSessionStopped {
        command_seq: CommandSeq,
    },
}

impl std::fmt::Debug for InternalMessage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::CameraDevicesEnumerated { .. } => "CameraDevicesEnumerated",
            Self::EditPrepared { .. } => "EditPrepared",
            Self::ProductionPrepared { .. } => "ProductionPrepared",
            Self::DraftValidated { .. } => "DraftValidated",
            Self::DraftSaved { .. } => "DraftSaved",
            Self::TestPlanBuilt { .. } => "TestPlanBuilt",
            Self::ColorTargetExtracted { .. } => "ColorTargetExtracted",
            Self::ShapeTemplateExtracted { .. } => "ShapeTemplateExtracted",
            Self::CameraSessionStopped { .. } => "CameraSessionStopped",
        })
    }
}

pub(super) enum PendingCommand {
    Enumerate {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnumerateCameraDevicesResponse>,
    },
    EnterEdit {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnterEditModeResponse>,
    },
    EnterProduction {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnterProductionModeResponse>,
    },
    Validate {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ValidateDraftResponse>,
    },
    Save {
        command_seq: CommandSeq,
        respond: oneshot::Sender<SaveDraftResponse>,
        saved_config: InspectionSchemeConfig,
        draft_version: u64,
    },
    Test {
        command_seq: CommandSeq,
        respond: oneshot::Sender<StartTestInspectionResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
    },
    ExtractColor {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ExtractColorTargetResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
        draft_version: u64,
        existing_stage_id: Option<crate::domain::id::StageId>,
        expected_operator_id: crate::domain::id::OperatorId,
    },
    ExtractShape {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ExtractShapeTemplateResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
        draft_version: u64,
        source_stage_id: Option<crate::domain::id::StageId>,
        expected_operator_id: crate::domain::id::OperatorId,
    },
    ReturnHome {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ReturnHomeResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
    },
}

impl PendingCommand {
    pub(super) const fn command_seq(&self) -> CommandSeq {
        match self {
            Self::Enumerate { command_seq, .. }
            | Self::EnterEdit { command_seq, .. }
            | Self::EnterProduction { command_seq, .. }
            | Self::Validate { command_seq, .. }
            | Self::Save { command_seq, .. }
            | Self::Test { command_seq, .. }
            | Self::ExtractColor { command_seq, .. }
            | Self::ExtractShape { command_seq, .. }
            | Self::ReturnHome { command_seq, .. } => *command_seq,
        }
    }
}

/// Cloneable reliable command boundary for the application controller.
#[derive(Clone)]
pub struct AppControllerClient {
    pub(super) mailbox: mpsc::Sender<Command>,
}

impl AppControllerClient {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn disconnected_for_test() -> Self {
        let (mailbox, receiver) = mpsc::channel(1);
        drop(receiver);
        Self { mailbox }
    }
    pub async fn confirm_color_for_insert(
        &self,
        request: crate::application::authoring::ConfirmAuthoring,
    ) -> crate::application::editing::ConfirmColorFormResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ConfirmColorForInsert { request, respond })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ConfirmColorForInsert response")
    }

    pub async fn edit_draft(
        &self,
        expected_draft_version: u64,
        request: crate::application::editing::EditRequest,
    ) -> ModifyDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EditDraft {
                expected_draft_version,
                request,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EditDraft response")
    }

    pub async fn cancel_authoring(
        &self,
        request: crate::application::authoring::CancelAuthoring,
    ) -> bool {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::CancelAuthoring { request, respond })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped CancelAuthoring response")
    }
    pub async fn enumerate_camera_devices(&self) -> EnumerateCameraDevicesResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnumerateCameraDevices(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EnumerateCameraDevices response")
    }

    pub async fn enter_edit_mode(
        &self,
        path: PathBuf,
        camera_device_id: String,
    ) -> EnterEditModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterEditMode {
                path,
                camera_device_id,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EnterEditMode response")
    }

    pub async fn modify_draft(
        &self,
        expected_draft_version: u64,
        mutation: DraftMutation,
    ) -> ModifyDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ModifyDraft {
                expected_draft_version,
                mutation,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ModifyDraft response")
    }

    pub async fn extract_color_target(
        &self,
        expected_draft_version: u64,
        stage_id: crate::domain::id::StageId,
    ) -> ExtractColorTargetResponse {
        self.extract_color_target_from(
            expected_draft_version,
            ColorExtractionSource::ExistingStage { stage_id },
        )
        .await
    }

    pub async fn extract_color_target_from(
        &self,
        expected_draft_version: u64,
        source: ColorExtractionSource,
    ) -> ExtractColorTargetResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ExtractColorTarget {
                expected_draft_version,
                source,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ExtractColorTarget response")
    }

    pub async fn extract_shape_template(
        &self,
        expected_draft_version: u64,
        source: ShapeExtractionSource,
    ) -> ExtractShapeTemplateResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ExtractShapeTemplate {
                expected_draft_version,
                source,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ExtractShapeTemplate response")
    }

    pub async fn validate_draft(&self) -> ValidateDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ValidateDraft(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ValidateDraft response")
    }

    pub async fn save_draft(&self) -> SaveDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::SaveDraft(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped SaveDraft response")
    }

    pub async fn start_test_inspection(&self) -> StartTestInspectionResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::StartTestInspection(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped StartTestInspection response")
    }
    pub async fn enter_production_mode(
        &self,
        path: PathBuf,
        camera_device_id: String,
    ) -> EnterProductionModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterProductionMode {
                path,
                camera_device_id,
                respond,
            })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped EnterProductionMode response")
    }

    pub async fn start_production_inspection(&self) -> StartProductionInspectionResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::StartProductionInspection(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped StartProductionInspection response")
    }

    pub async fn return_home(&self) -> ReturnHomeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ReturnHome(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ReturnHome response")
    }

    /// Requests the unique graceful shutdown flow and waits for its reliable completion.
    pub async fn shutdown(&self) -> ShutdownCompleted {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::Shutdown(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped Shutdown response")
    }
}
