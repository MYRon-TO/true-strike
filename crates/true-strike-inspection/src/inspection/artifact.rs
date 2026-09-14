//! Task-scoped, typed derived-artifact production and successful-result caching.

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use crate::domain::frame::Frame;
use crate::execution_contracts::CancellationObserver;

pub use crate::execution_contracts::{
    ArtifactKey, ArtifactKind, ArtifactParameter, ArtifactType, BoundArtifactKey,
    CancellationContract, DerivedArtifactDescriptor, DerivedArtifactError, DerivedArtifactOutcome,
    ErasedArtifactOutcome, ErasedArtifactRequest,
};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ArtifactCacheKey {
    kind: ArtifactKind,
    artifact_type: ArtifactType,
    parameters: Vec<ArtifactParameter>,
}

impl From<&BoundArtifactKey> for ArtifactCacheKey {
    fn from(key: &BoundArtifactKey) -> Self {
        Self {
            kind: ArtifactKind::new(key.artifact_kind.clone()),
            artifact_type: key.artifact_type.clone(),
            parameters: key.parameters.clone(),
        }
    }
}

impl From<&ErasedArtifactRequest> for ArtifactCacheKey {
    fn from(request: &ErasedArtifactRequest) -> Self {
        Self {
            kind: request.kind().clone(),
            artifact_type: request.artifact_type().clone(),
            parameters: request.parameters().to_vec(),
        }
    }
}

/// A capability restricted to one stage's statically bound keys and one Core invocation.
pub struct TaskArtifactProvider<'a> {
    frame: &'a Frame,
    cancellation: &'a CancellationObserver,
    producers: &'a [DerivedArtifactDescriptor],
    allowed_keys: Vec<ArtifactCacheKey>,
    allowed_wrapper_errors: &'a [String],
    cache: HashMap<ArtifactCacheKey, Arc<dyn Any + Send + Sync>>,
}

impl<'a> TaskArtifactProvider<'a> {
    pub fn new(
        frame: &'a Frame,
        producers: &'a [DerivedArtifactDescriptor],
        cancellation: &'a CancellationObserver,
        allowed_keys: &[BoundArtifactKey],
        allowed_wrapper_errors: &'a [String],
    ) -> Self {
        Self {
            frame,
            cancellation,
            producers,
            allowed_keys: allowed_keys.iter().map(ArtifactCacheKey::from).collect(),
            allowed_wrapper_errors,
            cache: HashMap::new(),
        }
    }

    /// Restricts access for one stage without rebuilding or clearing the task cache.
    pub fn stage_view<'provider>(
        &'provider mut self,
        allowed_keys: &[BoundArtifactKey],
        allowed_wrapper_errors: &'provider [String],
    ) -> StageArtifactProvider<'provider, 'a> {
        StageArtifactProvider {
            provider: self,
            allowed_keys: allowed_keys.iter().map(ArtifactCacheKey::from).collect(),
            allowed_wrapper_errors,
        }
    }

    pub fn request<T: Any + Send + Sync>(
        &mut self,
        key: &ArtifactKey<T>,
        wrapper_error_code: &str,
    ) -> DerivedArtifactOutcome<T> {
        (self as &mut dyn crate::execution_contracts::ArtifactProvider)
            .request(key, wrapper_error_code)
    }

    fn request_erased_internal(
        &mut self,
        request: ErasedArtifactRequest,
        wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        let erased = ArtifactCacheKey::from(&request);
        assert!(
            self.allowed_keys.contains(&erased),
            "undeclared artifact key"
        );
        let descriptor = self
            .producers
            .iter()
            .find(|producer| &producer.artifact_kind == request.kind())
            .expect("declared ArtifactKind has no producer");
        assert_eq!(
            &descriptor.output_type,
            request.artifact_type(),
            "ArtifactType mismatch"
        );
        assert_eq!(
            descriptor.rust_type_id(),
            request.rust_type_id(),
            "Rust artifact type mismatch"
        );

        if let Some(value) = self.cache.get(&erased) {
            return ErasedArtifactOutcome::Completed(Arc::clone(value));
        }

        match descriptor.produce(self.frame, request.parameters(), self.cancellation) {
            ErasedArtifactOutcome::Completed(value) => {
                assert_eq!(
                    value.as_ref().type_id(),
                    request.rust_type_id(),
                    "producer returned the wrong Rust artifact type"
                );
                self.cache.insert(erased, Arc::clone(&value));
                ErasedArtifactOutcome::Completed(value)
            }
            ErasedArtifactOutcome::Failed(error) => {
                assert!(
                    descriptor.execution_error_codes.contains(&error.code),
                    "producer returned undeclared artifact error"
                );
                assert!(
                    self.allowed_wrapper_errors
                        .iter()
                        .any(|code| code == wrapper_error_code),
                    "operator used undeclared artifact error wrapper"
                );
                ErasedArtifactOutcome::Failed(DerivedArtifactError {
                    code: wrapper_error_code.into(),
                    diagnostic: format!(
                        "artifact {} failed with {}: {}",
                        request.kind().as_str(),
                        error.code,
                        error.diagnostic
                    ),
                })
            }
            ErasedArtifactOutcome::Cancelled => ErasedArtifactOutcome::Cancelled,
        }
    }
}

/// A stage-scoped capability over one task provider.
pub struct StageArtifactProvider<'provider, 'task> {
    provider: &'provider mut TaskArtifactProvider<'task>,
    allowed_keys: Vec<ArtifactCacheKey>,
    allowed_wrapper_errors: &'provider [String],
}

impl crate::execution_contracts::ArtifactProvider for StageArtifactProvider<'_, '_> {
    fn request_erased(
        &mut self,
        request: ErasedArtifactRequest,
        wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        assert!(
            self.allowed_keys
                .contains(&ArtifactCacheKey::from(&request)),
            "undeclared artifact key"
        );
        assert!(
            self.allowed_wrapper_errors
                .iter()
                .any(|code| code == wrapper_error_code),
            "operator used undeclared artifact error wrapper"
        );
        self.provider
            .request_erased_internal(request, wrapper_error_code)
    }
}

impl crate::execution_contracts::ArtifactProvider for TaskArtifactProvider<'_> {
    fn request_erased(
        &mut self,
        request: ErasedArtifactRequest,
        wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        self.request_erased_internal(request, wrapper_error_code)
    }
}

#[cfg(test)]
#[path = "artifact_tests.rs"]
mod tests;
