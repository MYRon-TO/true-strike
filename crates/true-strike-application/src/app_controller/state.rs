//! Application lifecycle and mutually exclusive application mode state.

use std::{path::PathBuf, sync::Arc};

use super::snapshot::{
    AcceptedInspectionStatus, AcceptedInspectionView, DraftContentId, InspectionSource,
};
use crate::inspection::message::{InspectionEvent, InspectionMetadata, InspectionScope};
use crate::{
    domain::id::ModeSessionId, inspection::presentation::InspectionPresentation,
    inspection_plan::InspectionPlan, scheme_config::InspectionSchemeConfig,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationLifecycle {
    Starting,
    Running,
    ShuttingDown,
    Terminated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppMode {
    Home,
    ProductionMode,
    EditMode,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Home;

#[derive(Clone, Debug)]
pub struct EditMode {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub draft_config: InspectionSchemeConfig,
    pub draft_version: u64,
    pub draft_content_id: DraftContentId,
    pub feedback: InspectionFeedback,
}

#[derive(Clone, Debug)]
pub struct ProductionMode {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub loaded_config: InspectionSchemeConfig,
    pub production_plan: Arc<InspectionPlan>,
    pub feedback: InspectionFeedback,
}

impl InspectionSource {
    pub(super) fn capture(
        config: &InspectionSchemeConfig,
        scope: &InspectionScope,
        draft_content_id: Option<DraftContentId>,
    ) -> Self {
        let channels = config
            .channels
            .iter()
            .filter(|channel| match scope {
                InspectionScope::Workpiece => true,
                InspectionScope::Channel(id) => &channel.channel_id == id,
            })
            .map(|channel| super::message::ChannelSummary {
                channel_id: channel.channel_id.clone(),
                display_name: channel.display_name.clone(),
            })
            .collect();
        Self {
            channels,
            draft_content_id,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct InspectionFeedback {
    pub(super) latest_accepted: Option<AcceptedInspectionView>,
    pub(super) presentation_source: Option<InspectionSource>,
    pub(super) presentation: Option<Arc<InspectionPresentation>>,
}

impl InspectionFeedback {
    pub(super) fn accept(&mut self, metadata: &InspectionMetadata, source: InspectionSource) {
        self.latest_accepted = Some(AcceptedInspectionView {
            metadata: metadata.clone(),
            source,
            status: AcceptedInspectionStatus::Accepted,
        });
    }

    pub(super) fn observe(&mut self, session: ModeSessionId, event: InspectionEvent) -> bool {
        let Some(accepted) = self.latest_accepted.as_mut() else {
            return false;
        };
        let metadata = match &event {
            InspectionEvent::InspectionCompleted { presentation }
            | InspectionEvent::InspectionFailed { presentation } => presentation.metadata(),
            InspectionEvent::InspectionTimedOut { metadata } => metadata,
        };
        if accepted.status != AcceptedInspectionStatus::Accepted
            || metadata.mode_session_id() != session
            || accepted.metadata.mode_session_id() != session
            || metadata.inspection_id() != accepted.metadata.inspection_id()
        {
            return false;
        }
        let (presentation, status) = match event {
            InspectionEvent::InspectionCompleted { presentation } => {
                (Some(presentation), AcceptedInspectionStatus::Completed)
            }
            InspectionEvent::InspectionFailed { presentation } => {
                (Some(presentation), AcceptedInspectionStatus::Failed)
            }
            InspectionEvent::InspectionTimedOut { .. } => {
                (None, AcceptedInspectionStatus::TimedOut)
            }
        };
        accepted.status = status;
        if let Some(presentation) = presentation {
            self.presentation = Some(Arc::new(presentation));
            self.presentation_source = Some(accepted.source.clone());
        }
        true
    }
}

#[derive(Clone, Debug)]
pub enum AppState {
    Home(Home),
    EditMode(EditMode),
    ProductionMode(ProductionMode),
}

impl AppState {
    #[must_use]
    pub const fn mode(&self) -> AppMode {
        match self {
            Self::Home(_) => AppMode::Home,
            Self::EditMode(_) => AppMode::EditMode,
            Self::ProductionMode(_) => AppMode::ProductionMode,
        }
    }

    #[must_use]
    pub const fn mode_session_id(&self) -> Option<ModeSessionId> {
        match self {
            Self::Home(_) => None,
            Self::EditMode(state) => Some(state.mode_session_id),
            Self::ProductionMode(state) => Some(state.mode_session_id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_and_stage_six_modes_are_closed_and_distinct() {
        assert_ne!(
            ApplicationLifecycle::Starting,
            ApplicationLifecycle::Running
        );
        assert_ne!(
            ApplicationLifecycle::Running,
            ApplicationLifecycle::ShuttingDown
        );
        assert_ne!(
            ApplicationLifecycle::ShuttingDown,
            ApplicationLifecycle::Terminated
        );

        let home = AppState::Home(Home);
        assert_eq!(home.mode(), AppMode::Home);
        assert_eq!(home.mode_session_id(), None);
    }
}
