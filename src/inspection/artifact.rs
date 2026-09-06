//! Task-scoped, typed derived-artifact production and successful-result caching.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::domain::frame::Frame;
use crate::execution_contracts::CancellationObserver;
use crate::scheme::model::ParameterValue;
use crate::scheme::plan::BoundArtifactKey;
use crate::scheme::registry::CancellationContract;

use crate::execution_contracts::ErasedKey;
pub use crate::execution_contracts::{
    ArtifactKey, ArtifactKind, ArtifactParameter, ArtifactType, DerivedArtifactError,
    DerivedArtifactOutcome, ErasedArtifactOutcome, ErasedArtifactRequest,
};

impl From<&ParameterValue> for ArtifactParameter {
    fn from(value: &ParameterValue) -> Self {
        match value {
            ParameterValue::Null => Self::Null,
            ParameterValue::Bool(v) => Self::Bool(*v),
            ParameterValue::Int64(v) => Self::Int64(*v),
            ParameterValue::Float64(v) => Self::Float64(v.get().to_bits()),
            ParameterValue::String(v) => Self::String(v.clone()),
            ParameterValue::Array(v) => Self::Array(v.iter().map(Self::from).collect()),
            ParameterValue::Object(v) => Self::Object(
                v.iter()
                    .map(|(name, value)| (name.clone(), Self::from(value)))
                    .collect(),
            ),
        }
    }
}

trait ErasedProducer: Send + Sync {
    fn produce(
        &self,
        frame: &Frame,
        parameters: &[ArtifactParameter],
        cancellation: &CancellationObserver,
    ) -> ErasedArtifactOutcome;
    fn rust_type_id(&self) -> TypeId;
}

struct TypedProducer<T> {
    producer: fn(&Frame, &[ArtifactParameter], &CancellationObserver) -> DerivedArtifactOutcome<T>,
}

impl<T: Any + Send + Sync> ErasedProducer for TypedProducer<T> {
    fn produce(
        &self,
        frame: &Frame,
        parameters: &[ArtifactParameter],
        cancellation: &CancellationObserver,
    ) -> ErasedArtifactOutcome {
        match (self.producer)(frame, parameters, cancellation) {
            DerivedArtifactOutcome::Completed(value) => ErasedArtifactOutcome::Completed(value),
            DerivedArtifactOutcome::Failed(error) => ErasedArtifactOutcome::Failed(error),
            DerivedArtifactOutcome::Cancelled => ErasedArtifactOutcome::Cancelled,
        }
    }

    fn rust_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }
}

#[derive(Clone)]
pub struct DerivedArtifactDescriptor {
    pub artifact_kind: ArtifactKind,
    pub output_type: ArtifactType,
    pub parameter_contract: String,
    pub execution_error_codes: Vec<String>,
    pub cancellation_contract: CancellationContract,
    producer: Arc<dyn ErasedProducer>,
}

impl fmt::Debug for DerivedArtifactDescriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DerivedArtifactDescriptor")
            .field("artifact_kind", &self.artifact_kind)
            .field("output_type", &self.output_type)
            .field("parameter_contract", &self.parameter_contract)
            .field("execution_error_codes", &self.execution_error_codes)
            .field("cancellation_contract", &self.cancellation_contract)
            .finish_non_exhaustive()
    }
}

impl DerivedArtifactDescriptor {
    pub fn new<T: Any + Send + Sync>(
        artifact_kind: ArtifactKind,
        output_type: ArtifactType,
        parameter_contract: impl Into<String>,
        execution_error_codes: Vec<String>,
        cancellation_contract: CancellationContract,
        producer: fn(
            &Frame,
            &[ArtifactParameter],
            &CancellationObserver,
        ) -> DerivedArtifactOutcome<T>,
    ) -> Self {
        Self {
            artifact_kind,
            output_type,
            parameter_contract: parameter_contract.into(),
            execution_error_codes,
            cancellation_contract,
            producer: Arc::new(TypedProducer { producer }),
        }
    }
}

/// A capability restricted to one stage's statically bound keys and one Core invocation.
pub struct TaskArtifactProvider<'a> {
    frame: &'a Frame,
    cancellation: &'a CancellationObserver,
    producers: &'a [DerivedArtifactDescriptor],
    allowed_keys: Vec<ErasedKey>,
    allowed_wrapper_errors: &'a [String],
    cache: HashMap<ErasedKey, Arc<dyn Any + Send + Sync>>,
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
            allowed_keys: allowed_keys
                .iter()
                .map(|key| ErasedKey {
                    kind: ArtifactKind::new(key.artifact_kind.clone()),
                    artifact_type: key.artifact_type.clone(),
                    parameters: key.parameters.iter().map(ArtifactParameter::from).collect(),
                })
                .collect(),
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
            allowed_keys: allowed_keys
                .iter()
                .map(|key| ErasedKey {
                    kind: ArtifactKind::new(key.artifact_kind.clone()),
                    artifact_type: key.artifact_type.clone(),
                    parameters: key.parameters.iter().map(ArtifactParameter::from).collect(),
                })
                .collect(),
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
        let erased = request.key;
        assert!(
            self.allowed_keys.contains(&erased),
            "undeclared artifact key"
        );
        let descriptor = self
            .producers
            .iter()
            .find(|producer| producer.artifact_kind == erased.kind)
            .expect("declared ArtifactKind has no producer");
        assert_eq!(
            &descriptor.output_type, &erased.artifact_type,
            "ArtifactType mismatch"
        );
        assert_eq!(
            descriptor.producer.rust_type_id(),
            request.rust_type_id,
            "Rust artifact type mismatch"
        );

        if let Some(value) = self.cache.get(&erased) {
            return ErasedArtifactOutcome::Completed(Arc::clone(value));
        }

        match descriptor
            .producer
            .produce(self.frame, &erased.parameters, self.cancellation)
        {
            ErasedArtifactOutcome::Completed(value) => {
                assert_eq!(
                    value.as_ref().type_id(),
                    request.rust_type_id,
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
                        erased.kind.as_str(),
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
    allowed_keys: Vec<ErasedKey>,
    allowed_wrapper_errors: &'provider [String],
}

impl crate::execution_contracts::ArtifactProvider for StageArtifactProvider<'_, '_> {
    fn request_erased(
        &mut self,
        request: ErasedArtifactRequest,
        wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        assert!(
            self.allowed_keys.contains(&request.key),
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
