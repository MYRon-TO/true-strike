//! Application lifecycle and mutually exclusive application mode state.

use std::{path::PathBuf, sync::Arc};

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
    pub presentation: Option<Arc<InspectionPresentation>>,
}

#[derive(Clone, Debug)]
pub struct ProductionMode {
    pub mode_session_id: ModeSessionId,
    pub config_path: PathBuf,
    pub loaded_config: InspectionSchemeConfig,
    pub production_plan: Arc<InspectionPlan>,
    pub presentation: Option<Arc<InspectionPresentation>>,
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
