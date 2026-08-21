//! Task-scoped, typed derived-artifact production and successful-result caching.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::Arc;

use crate::domain::frame::Frame;
use crate::inspection::cancellation::CancellationObserver;
use crate::scheme::model::ParameterValue;
use crate::scheme::plan::BoundArtifactKey;
use crate::scheme::registry::{ArtifactType, CancellationContract};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ArtifactKind(String);

impl ArtifactKind {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        assert!(valid_stable_name(&value), "invalid ArtifactKind");
        Self(value)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn valid_stable_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('a'..='z'))
        && value.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ArtifactParameter {
    Null,
    Bool(bool),
    Int64(i64),
    Float64(u64),
    String(String),
    Array(Vec<Self>),
    Object(Vec<(String, Self)>),
}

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

#[derive(Clone, Debug)]
pub struct ArtifactKey<T> {
    kind: ArtifactKind,
    artifact_type: ArtifactType,
    parameters: Vec<ArtifactParameter>,
    marker: PhantomData<fn() -> T>,
}

impl<T> ArtifactKey<T> {
    pub fn new(
        kind: ArtifactKind,
        artifact_type: ArtifactType,
        parameters: Vec<ArtifactParameter>,
    ) -> Self {
        Self {
            kind,
            artifact_type,
            parameters,
            marker: PhantomData,
        }
    }

    pub fn kind(&self) -> &ArtifactKind {
        &self.kind
    }

    pub fn artifact_type(&self) -> ArtifactType {
        self.artifact_type.clone()
    }

    pub fn parameters(&self) -> &[ArtifactParameter] {
        &self.parameters
    }
}

impl<T> PartialEq for ArtifactKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.artifact_type == other.artifact_type
            && self.parameters == other.parameters
    }
}
impl<T> Eq for ArtifactKey<T> {}
impl<T> Hash for ArtifactKey<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.artifact_type.hash(state);
        self.parameters.hash(state);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedArtifactError {
    pub code: String,
    pub diagnostic: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DerivedArtifactOutcome<T> {
    Completed(Arc<T>),
    Failed(DerivedArtifactError),
    Cancelled,
}

#[doc(hidden)]
pub enum ErasedArtifactOutcome {
    Completed(Arc<dyn Any + Send + Sync>),
    Failed(DerivedArtifactError),
    Cancelled,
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

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ErasedKey {
    kind: ArtifactKind,
    artifact_type: ArtifactType,
    parameters: Vec<ArtifactParameter>,
}

#[doc(hidden)]
pub struct ErasedArtifactRequest {
    key: ErasedKey,
    rust_type_id: TypeId,
}

impl ErasedArtifactRequest {
    pub(crate) fn typed<T: Any>(key: &ArtifactKey<T>) -> Self {
        Self {
            key: ErasedKey {
                kind: key.kind.clone(),
                artifact_type: key.artifact_type.clone(),
                parameters: key.parameters.clone(),
            },
            rust_type_id: TypeId::of::<T>(),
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
        (self as &mut dyn crate::inspection::operator::ArtifactProvider)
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

impl crate::inspection::operator::ArtifactProvider for StageArtifactProvider<'_, '_> {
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

impl crate::inspection::operator::ArtifactProvider for TaskArtifactProvider<'_> {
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
