//! Command mailbox protocol: client handle and the command/response message types.

use super::*;

pub(super) enum Command {
    BeginPairing {
        source: PairingSource,
        respond: oneshot::Sender<BeginPairingResponse>,
    },
    StartDevicePreview {
        pairing_id: PairingId,
        device_id: String,
        respond: oneshot::Sender<StartDevicePreviewResponse>,
    },
    StopDevicePreview {
        pairing_id: PairingId,
        device_id: String,
        respond: oneshot::Sender<StopDevicePreviewResponse>,
    },
    CancelPairing {
        pairing_id: PairingId,
        respond: oneshot::Sender<CancelPairingResponse>,
    },
    ConfirmColorForInsert {
        request: crate::application::authoring::ConfirmAuthoring,
        respond: oneshot::Sender<crate::application::editing::ConfirmColorFormResponse>,
    },
    CancelAuthoring {
        request: crate::application::authoring::CancelAuthoring,
        respond: oneshot::Sender<bool>,
    },
    ListSchemeChannels {
        path: PathBuf,
        respond: oneshot::Sender<ListSchemeChannelsResponse>,
    },
    ApplyEditBindings {
        pairing_id: PairingId,
        expected_draft_version: u64,
        assignments: Vec<ChannelAssignment>,
        retained: Vec<(ChannelId, CaptureId)>,
        respond: oneshot::Sender<ApplyEditBindingsResponse>,
    },
    EnterEditMode {
        path: PathBuf,
        respond: oneshot::Sender<EnterEditModeResponse>,
    },
    EnterProductionMode {
        path: PathBuf,
        pairing_id: PairingId,
        assignments: Vec<ChannelAssignment>,
        respond: oneshot::Sender<EnterProductionModeResponse>,
    },
    ModifyDraft {
        expected_draft_version: u64,
        input: super::editing::DraftInput,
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
    StartTestInspection(
        InspectionScope,
        oneshot::Sender<StartTestInspectionResponse>,
    ),
    StartProductionInspection(oneshot::Sender<StartProductionInspectionResponse>),
    ReturnHome(oneshot::Sender<ReturnHomeResponse>),
    Shutdown(oneshot::Sender<ShutdownCompleted>),
}

pub(super) enum InternalMessage {
    PreviewOpened {
        command_seq: CommandSeq,
        result: Result<crate::camera::actor::CameraSession, CameraUnavailableReason>,
    },
    CapturesReleased {
        command_seq: CommandSeq,
    },
    ChannelsListed {
        command_seq: CommandSeq,
        result: Result<Vec<ChannelSummary>, AppCommandError>,
    },
    EditOpened {
        command_seq: CommandSeq,
        result: Result<OpenBatch, CameraUnavailable>,
    },
    CameraDevicesEnumerated {
        command_seq: CommandSeq,
        result: Result<
            Vec<crate::camera::adapter::CameraDeviceSummary>,
            crate::camera::adapter::CameraEnumerationError,
        >,
    },
    EditPrepared {
        command_seq: CommandSeq,
        result: Result<LoadedEditScheme, AppCommandError>,
    },
    ProductionPrepared {
        command_seq: CommandSeq,
        result: Result<(LoadedProductionScheme, OpenBatch), ModePreparationError>,
    },
    DraftValidated {
        command_seq: CommandSeq,
        result: Result<(), AppCommandError>,
    },
    DraftSaved {
        command_seq: CommandSeq,
        result: Result<(InspectionSchemeConfig, u64), AppCommandError>,
    },
    TestPlanBuilt {
        command_seq: CommandSeq,
        result: Result<InspectionTaskPlan, AppCommandError>,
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
            Self::PreviewOpened { .. } => "PreviewOpened",
            Self::CapturesReleased { .. } => "CapturesReleased",
            Self::ChannelsListed { .. } => "ChannelsListed",
            Self::EditOpened { .. } => "EditOpened",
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
    BeginPairing {
        command_seq: CommandSeq,
        source: PairingSource,
        respond: oneshot::Sender<BeginPairingResponse>,
    },
    StartDevicePreview {
        command_seq: CommandSeq,
        device_id: String,
        respond: oneshot::Sender<StartDevicePreviewResponse>,
    },
    StopDevicePreview {
        command_seq: CommandSeq,
        respond: oneshot::Sender<StopDevicePreviewResponse>,
    },
    CancelPairing {
        command_seq: CommandSeq,
        respond: oneshot::Sender<CancelPairingResponse>,
    },
    RemoveChannel {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ModifyDraftResponse>,
        response: ModifyDraftResponse,
    },
    ListSchemeChannels {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ListSchemeChannelsResponse>,
    },
    ApplyEditBindings {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ApplyEditBindingsResponse>,
    },
    EditCommitted {
        command_seq: CommandSeq,
        respond: oneshot::Sender<ApplyEditBindingsResponse>,
        bindings: Vec<CameraBinding>,
    },
    ProductionCommitted {
        command_seq: CommandSeq,
        respond: oneshot::Sender<EnterProductionModeResponse>,
        id: crate::domain::id::ModeSessionId,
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
    },
    Test {
        source: super::super::snapshot::InspectionSource,
        timer: RequestTimer,
        command_seq: CommandSeq,
        respond: oneshot::Sender<StartTestInspectionResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
    },
    ExtractColor {
        channel_id: ChannelId,
        command_seq: CommandSeq,
        respond: oneshot::Sender<ExtractColorTargetResponse>,
        mode_session_id: crate::domain::id::ModeSessionId,
        draft_version: u64,
        existing_stage_id: Option<crate::domain::id::StageId>,
        expected_operator_id: crate::domain::id::OperatorId,
    },
    ExtractShape {
        channel_id: ChannelId,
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
        mode_session_id: Option<crate::domain::id::ModeSessionId>,
    },
}

impl PendingCommand {
    pub(super) const fn command_seq(&self) -> CommandSeq {
        match self {
            Self::RemoveChannel { command_seq, .. }
            | Self::BeginPairing { command_seq, .. }
            | Self::StartDevicePreview { command_seq, .. }
            | Self::StopDevicePreview { command_seq, .. }
            | Self::CancelPairing { command_seq, .. }
            | Self::ListSchemeChannels { command_seq, .. }
            | Self::ApplyEditBindings { command_seq, .. }
            | Self::EditCommitted { command_seq, .. }
            | Self::ProductionCommitted { command_seq, .. }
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
    async fn request<T>(&self, command: impl FnOnce(oneshot::Sender<T>) -> Command) -> T {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(command(respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped pairing response")
    }

    pub async fn begin_pairing(&self, source: PairingSource) -> BeginPairingResponse {
        self.request(|respond| Command::BeginPairing { source, respond })
            .await
    }
    pub async fn start_device_preview(
        &self,
        pairing_id: PairingId,
        device_id: String,
    ) -> StartDevicePreviewResponse {
        self.request(|respond| Command::StartDevicePreview {
            pairing_id,
            device_id,
            respond,
        })
        .await
    }
    pub async fn stop_device_preview(
        &self,
        pairing_id: PairingId,
        device_id: String,
    ) -> StopDevicePreviewResponse {
        self.request(|respond| Command::StopDevicePreview {
            pairing_id,
            device_id,
            respond,
        })
        .await
    }
    pub async fn cancel_pairing(&self, pairing_id: PairingId) -> CancelPairingResponse {
        self.request(|respond| Command::CancelPairing {
            pairing_id,
            respond,
        })
        .await
    }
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
        self.submit_draft(
            expected_draft_version,
            super::editing::DraftInput::Edit(request),
        )
        .await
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
    pub async fn list_scheme_channels(&self, path: PathBuf) -> ListSchemeChannelsResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ListSchemeChannels { path, respond })
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped ListSchemeChannels response")
    }

    pub async fn apply_edit_bindings(
        &self,
        pairing_id: PairingId,
        expected_draft_version: u64,
        assignments: Vec<ChannelAssignment>,
    ) -> ApplyEditBindingsResponse {
        self.apply_edit_bindings_with_retained(
            pairing_id,
            expected_draft_version,
            assignments,
            Vec::new(),
        )
        .await
    }

    /// Automatically retained channels must still use the observed capture and device.
    pub async fn apply_edit_bindings_with_retained(
        &self,
        pairing_id: PairingId,
        expected_draft_version: u64,
        assignments: Vec<ChannelAssignment>,
        retained: Vec<(ChannelId, CaptureId)>,
    ) -> ApplyEditBindingsResponse {
        self.request(|respond| Command::ApplyEditBindings {
            pairing_id,
            expected_draft_version,
            assignments,
            retained,
            respond,
        })
        .await
    }

    pub async fn enter_edit_mode(&self, path: PathBuf) -> EnterEditModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterEditMode { path, respond })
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
        self.submit_draft(
            expected_draft_version,
            super::editing::DraftInput::Mutation(mutation),
        )
        .await
    }

    async fn submit_draft(
        &self,
        expected_draft_version: u64,
        input: super::editing::DraftInput,
    ) -> ModifyDraftResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::ModifyDraft {
                expected_draft_version,
                input,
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

    pub async fn start_test_inspection(
        &self,
        scope: InspectionScope,
    ) -> StartTestInspectionResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::StartTestInspection(scope, respond))
            .await
            .expect("app controller command mailbox closed unexpectedly");
        response
            .await
            .expect("app controller dropped StartTestInspection response")
    }
    pub async fn enter_production_mode(
        &self,
        path: PathBuf,
        pairing_id: PairingId,
        assignments: Vec<ChannelAssignment>,
    ) -> EnterProductionModeResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(Command::EnterProductionMode {
                path,
                pairing_id,
                assignments,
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
