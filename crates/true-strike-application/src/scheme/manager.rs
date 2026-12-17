//! Stateless production configuration loading and plan construction.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

use super::error::{AppCommandError, ConfigLoadPhase, ConfigSavePhase};
use super::model::{DraftMutation, InspectionSchemeConfig};
use super::storage::replace_atomically;
use super::{apply_draft_mutation, decode, encode, validate_config};
use crate::inspection::message::InspectionScope;
use crate::inspection_plan::{InspectionPlan, InspectionPlanBuilder, InspectionTaskPlan};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelSummary {
    pub channel_id: crate::domain::id::ChannelId,
    pub display_name: String,
}

/// A complete, owned production-scheme load result.
#[derive(Debug)]
pub struct LoadedProductionScheme {
    pub config_path: PathBuf,
    pub config: InspectionSchemeConfig,
    pub plan: Arc<InspectionPlan>,
}

/// A complete, owned edit-scheme load result. No plan is retained or returned.
#[derive(Debug)]
pub struct LoadedEditScheme {
    pub config_path: PathBuf,
    pub config: InspectionSchemeConfig,
}

/// Stateless access to scheme files using one immutable operator registry.
#[derive(Clone)]
pub struct SchemeManager {
    plan_builder: Arc<InspectionPlanBuilder>,
    #[cfg(test)]
    load_gate: Option<Arc<tokio::sync::Semaphore>>,
}

impl SchemeManager {
    #[must_use]
    pub fn new(plan_builder: Arc<InspectionPlanBuilder>) -> Self {
        Self {
            plan_builder,
            #[cfg(test)]
            load_gate: None,
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn from_registry(registry: Arc<crate::scheme::OperatorRegistry>) -> Self {
        Self::new(Arc::new(InspectionPlanBuilder::new(registry)))
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn with_load_gate(mut self, gate: Arc<tokio::sync::Semaphore>) -> Self {
        self.load_gate = Some(gate);
        self
    }

    pub async fn list_scheme_channels(
        &self,
        config_path: PathBuf,
    ) -> Result<Vec<ChannelSummary>, AppCommandError> {
        let loaded = self.load_for_edit(config_path).await?;
        Ok(loaded
            .config
            .channels
            .into_iter()
            .map(|channel| ChannelSummary {
                channel_id: channel.channel_id,
                display_name: channel.display_name,
            })
            .collect())
    }

    /// Loads, validates, and builds a production scheme outside Tokio worker threads.
    pub async fn load_for_production(
        &self,
        config_path: PathBuf,
    ) -> Result<LoadedProductionScheme, AppCommandError> {
        #[cfg(test)]
        if let Some(gate) = &self.load_gate {
            gate.acquire()
                .await
                .expect("Scheme Manager test load gate closed")
                .forget();
        }
        let plan_builder = Arc::clone(&self.plan_builder);
        crate::runtime::run_blocking(move || load(config_path, &plan_builder))
            .await
            .unwrap_or_else(|error| {
                panic!("Scheme Manager blocking infrastructure failed: {error:?}")
            })
            .value
    }

    /// Loads and completely validates an editable configuration without building a plan.
    pub async fn load_for_edit(
        &self,
        config_path: PathBuf,
    ) -> Result<LoadedEditScheme, AppCommandError> {
        let plan_builder = Arc::clone(&self.plan_builder);
        self.run_blocking(move || load_edit(config_path, &plan_builder))
            .await
    }

    /// Forms one field-validated candidate without complete configuration validation.
    pub fn apply_mutation(
        &self,
        config: &InspectionSchemeConfig,
        mutation: DraftMutation,
    ) -> Result<InspectionSchemeConfig, AppCommandError> {
        apply_draft_mutation(config, mutation, self.plan_builder.as_ref())
    }

    /// Performs complete static validation and does not build a plan.
    pub async fn validate_draft(
        &self,
        config: InspectionSchemeConfig,
    ) -> Result<(), AppCommandError> {
        let plan_builder = Arc::clone(&self.plan_builder);
        self.run_blocking(move || validate_config(&config, plan_builder.as_ref()))
            .await
    }

    /// Validate and compile only the command's requested scope.
    pub async fn build_test_plan(
        &self,
        config: InspectionSchemeConfig,
        scope: InspectionScope,
    ) -> Result<InspectionTaskPlan, AppCommandError> {
        let builder = Arc::clone(&self.plan_builder);
        self.run_blocking(move || match scope {
            InspectionScope::Channel(id) => builder
                .build_channel(&config, &id)
                .map(Arc::new)
                .map(InspectionTaskPlan::Channel),
            InspectionScope::Workpiece => builder
                .build(&config)
                .map(Arc::new)
                .map(InspectionTaskPlan::Workpiece),
        })
        .await
    }

    /// Validates, builds, serializes, and atomically replaces the original configuration.
    pub(crate) async fn save_draft(
        &self,
        config_path: PathBuf,
        config: InspectionSchemeConfig,
        next_versions: impl FnOnce() -> (u64, u64) + Send + 'static,
    ) -> Result<(InspectionSchemeConfig, u64), AppCommandError> {
        let plan_builder = Arc::clone(&self.plan_builder);
        self.run_blocking(move || save(config_path, config, &plan_builder, next_versions))
            .await
    }

    async fn run_blocking<T: Send + 'static>(
        &self,
        operation: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        crate::runtime::run_blocking(operation)
            .await
            .unwrap_or_else(|error| {
                panic!("Scheme Manager blocking infrastructure failed: {error:?}")
            })
            .value
    }
}

fn load(
    config_path: PathBuf,
    plan_builder: &InspectionPlanBuilder,
) -> Result<LoadedProductionScheme, AppCommandError> {
    let config = read_config(&config_path)?;
    validate_config(&config, plan_builder)?;
    let plan = build_validated_plan(&config, plan_builder);

    Ok(LoadedProductionScheme {
        config_path,
        config,
        plan: Arc::new(plan),
    })
}

fn load_edit(
    config_path: PathBuf,
    plan_builder: &InspectionPlanBuilder,
) -> Result<LoadedEditScheme, AppCommandError> {
    let config = read_config(&config_path)?;
    validate_config(&config, plan_builder)?;
    Ok(LoadedEditScheme {
        config_path,
        config,
    })
}

fn read_config(config_path: &std::path::Path) -> Result<InspectionSchemeConfig, AppCommandError> {
    let mut file = File::open(config_path)
        .map_err(|cause| load_failed(config_path, ConfigLoadPhase::Open, cause.to_string()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|cause| load_failed(config_path, ConfigLoadPhase::Read, cause.to_string()))?;
    decode(&bytes).map_err(|cause| {
        load_failed(
            config_path,
            ConfigLoadPhase::Decode,
            cause.diagnostic().to_owned(),
        )
    })
}

fn save(
    config_path: PathBuf,
    mut config: InspectionSchemeConfig,
    plan_builder: &InspectionPlanBuilder,
    next_versions: impl FnOnce() -> (u64, u64),
) -> Result<(InspectionSchemeConfig, u64), AppCommandError> {
    validate_config(&config, plan_builder)?;
    drop(build_validated_plan(&config, plan_builder));
    let (revision, draft_version) = next_versions();
    config.revision = revision;
    let bytes = encode(&config, plan_builder).map_err(|error| match error {
        AppCommandError::ConfigInvalid { diagnostic, .. } => AppCommandError::ConfigSaveFailed {
            config_path: config_path.clone(),
            phase: ConfigSavePhase::Serialize,
            diagnostic,
        },
        other => panic!("serializer returned unrelated error: {other:?}"),
    })?;
    replace_atomically(&config_path, &bytes)?;
    Ok((config, draft_version))
}

fn build_validated_plan(
    config: &InspectionSchemeConfig,
    plan_builder: &InspectionPlanBuilder,
) -> InspectionPlan {
    plan_builder
        .build(config)
        .unwrap_or_else(|error| panic!("validated scheme failed plan construction: {error:?}"))
}

fn load_failed(
    config_path: &std::path::Path,
    phase: ConfigLoadPhase,
    diagnostic: String,
) -> AppCommandError {
    AppCommandError::ConfigLoadFailed {
        config_path: config_path.to_path_buf(),
        phase,
        diagnostic,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use tempfile::{NamedTempFile, tempdir};

    use super::*;
    use crate::builtin_operators::registry::OperatorRegistry;
    use crate::scheme::error::ConfigLocation;

    const VALID_EMPTY: &[u8] = br#"{
        "format_version": 3,
        "scheme_id": "empty_production",
        "revision": 1,
        "name": "Empty production",
        "channels":[{"channel_id":"main","display_name":"Main","stages": []}],
        "decision_rule": {"kind": "always_pass"}
    }"#;

    fn manager() -> SchemeManager {
        SchemeManager::new(Arc::new(InspectionPlanBuilder::new(Arc::new(
            OperatorRegistry::formal(std::time::Duration::MAX),
        ))))
    }

    fn temp_file(bytes: &[u8]) -> NamedTempFile {
        let file = NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        file
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn valid_empty_execution_scheme_is_loaded_and_built() {
        let file = temp_file(VALID_EMPTY);
        let loaded = manager()
            .load_for_production(file.path().to_path_buf())
            .await
            .unwrap();

        assert_eq!(loaded.config_path, file.path());
        assert_eq!(loaded.config.scheme_id.as_str(), "empty_production");
        assert!(
            loaded
                .plan
                .channels()
                .iter()
                .all(|channel| channel.executable_stages().is_empty())
        );
        assert!(matches!(
            loaded.plan.decision_rule(),
            crate::scheme::ExecutableDecisionRule::AlwaysPass
        ));
    }

    #[tokio::test]
    async fn edit_load_build_and_atomic_save_are_stateless() {
        let file = temp_file(VALID_EMPTY);
        let manager = manager();
        let loaded = manager
            .load_for_edit(file.path().to_path_buf())
            .await
            .unwrap();
        assert_eq!(loaded.config.revision, 1);

        let candidate = manager
            .apply_mutation(
                &loaded.config,
                DraftMutation::SetName("Edited scheme".into()),
            )
            .unwrap();
        manager.validate_draft(candidate.clone()).await.unwrap();
        let plan = manager
            .build_test_plan(candidate.clone(), InspectionScope::Workpiece)
            .await
            .unwrap();
        assert_eq!(plan.revision(), 1);
        drop(plan);

        let (saved, version) = manager
            .save_draft(file.path().to_path_buf(), candidate, || (2, 3))
            .await
            .unwrap();
        assert_eq!((saved.revision, version), (2, 3));
        let reread = manager
            .load_for_edit(file.path().to_path_buf())
            .await
            .unwrap();
        assert_eq!(reread.config, saved);
        let bytes = std::fs::read(file.path()).unwrap();
        assert!(bytes.ends_with(b"\n"));
        let target_name = file.path().file_name().unwrap().to_string_lossy();
        assert!(
            std::fs::read_dir(file.path().parent().unwrap())
                .unwrap()
                .all(|entry| !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(&format!(".{target_name}.")))
        );
    }

    #[tokio::test]
    async fn field_valid_candidate_can_remain_completely_invalid() {
        let file = temp_file(VALID_EMPTY);
        let manager = manager();
        let loaded = manager
            .load_for_edit(file.path().to_path_buf())
            .await
            .unwrap();
        let candidate = manager
            .apply_mutation(
                &loaded.config,
                DraftMutation::SetDecisionRule(crate::scheme::DecisionRule::Expression(
                    crate::scheme::Expression::StageOutputRef {
                        stage_id: crate::domain::id::StageId::new("missing").unwrap(),
                        field_id: crate::domain::id::DecisionFieldId::new("matched").unwrap(),
                    },
                )),
            )
            .unwrap();
        assert!(manager.validate_draft(candidate).await.is_err());
    }

    #[tokio::test]
    async fn open_failure_has_stable_phase_and_path() {
        let path = tempdir().unwrap().path().join("missing.json");
        let error = manager()
            .load_for_production(path.clone())
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            AppCommandError::ConfigLoadFailed {
                config_path,
                phase: ConfigLoadPhase::Open,
                ..
            } if config_path == path
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn read_failure_is_distinct_from_open_failure() {
        let directory = tempdir().unwrap();
        let path = directory.path().to_path_buf();
        let error = manager()
            .load_for_production(path.clone())
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            AppCommandError::ConfigLoadFailed {
                config_path,
                phase: ConfigLoadPhase::Read,
                ..
            } if config_path == path
        ));
    }

    #[tokio::test]
    async fn strict_decode_failure_has_decode_phase() {
        let file = temp_file(b"\xef\xbb\xbf{}");
        let error = manager()
            .load_for_production(file.path().to_path_buf())
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            AppCommandError::ConfigLoadFailed {
                phase: ConfigLoadPhase::Decode,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn first_static_validation_error_is_returned_unchanged() {
        let file = temp_file(
            br#"{"format_version":3,"scheme_id":" invalid ","revision":0,"name":"","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        );
        let error = manager()
            .load_for_production(file.path().to_path_buf())
            .await
            .unwrap_err();

        assert!(matches!(
            error,
            AppCommandError::ConfigInvalid {
                location: ConfigLocation::SchemeId,
                ref code,
                ..
            } if code == "scheme.invalid_id"
        ));
    }

    #[test]
    #[should_panic(expected = "validated scheme failed plan construction")]
    fn plan_builder_error_at_validated_boundary_is_fatal() {
        let invalid = decode(
            br#"{"format_version":3,"scheme_id":"valid","revision":0,"name":"Valid","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        )
        .unwrap();
        let builder = InspectionPlanBuilder::new(Arc::new(OperatorRegistry::formal(
            std::time::Duration::MAX,
        )));

        let _ = build_validated_plan(&invalid, &builder);
    }

    #[tokio::test]
    async fn manager_does_not_retain_path_config_or_plan() {
        let file = temp_file(VALID_EMPTY);
        let path = file.path().to_path_buf();
        let manager = manager();
        let loaded = manager.load_for_production(path.clone()).await.unwrap();
        let plan: Weak<InspectionPlan> = Arc::downgrade(&loaded.plan);

        assert_eq!(Arc::strong_count(&loaded.plan), 1);
        drop(loaded);
        assert!(plan.upgrade().is_none());
        drop(file);
        assert!(!path.exists());

        let second = temp_file(VALID_EMPTY);
        manager
            .load_for_production(second.path().to_path_buf())
            .await
            .unwrap();
    }
}
