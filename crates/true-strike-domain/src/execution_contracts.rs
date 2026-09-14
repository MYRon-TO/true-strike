//! Neutral values shared by scheme configuration and inspection execution.

#[path = "descriptor.rs"]
pub mod descriptor;
pub use descriptor::{FloatBound, ParameterField, ParameterSchema};

use crate::{
    frame::Frame,
    id::{StageId, StageOutputFieldId},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiniteF64(f64);

impl FiniteF64 {
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    pub const fn get(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputType(pub String);

/// A closed value that can occur in a stage output field.
#[derive(Clone, Debug, PartialEq)]
pub enum StageOutputValue {
    Bool(bool),
    Int64(i64),
    Float64(FiniteF64),
    String(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageOutputField {
    pub field_id: StageOutputFieldId,
    pub value: StageOutputValue,
}

/// An immutable nominal output whose field order is descriptor order.
#[derive(Clone, Debug, PartialEq)]
pub struct StageOutput {
    pub output_type: StageOutputType,
    pub fields: Vec<StageOutputField>,
}

/// A completed stage output paired with its stable plan identity.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderedStageOutput {
    pub stage_id: StageId,
    pub output: StageOutput,
}

/// Numeric measurement values remain closed and do not implicitly convert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeasurementValue {
    Int64(i64),
    Float64(FiniteF64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeasurementUnit {
    Unitless,
    Degrees,
    Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    pub stage_id: StageId,
    pub field_id: StageOutputFieldId,
    pub value: MeasurementValue,
    pub unit: MeasurementUnit,
}

/// v1 reserves only the source boundary; formal operators do not invent defects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Defect {
    pub stage_id: StageId,
}

pub const MAX_PIXEL_POINT_SET_ELEMENTS: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationSemantic {
    SearchRegion,
    ExpectedTemplate,
    BestMatch,
    MissingTemplate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationGeometryKind {
    PixelRect,
    PixelPointSet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualizationCoordinateSystem {
    FramePixelTopLeftV1,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelPoint {
    x: FiniteF64,
    y: FiniteF64,
}

impl PixelPoint {
    #[must_use]
    pub fn new(x: FiniteF64, y: FiniteF64, frame: &Frame) -> Option<Self> {
        let width = f64::from(frame.image().width().get());
        let height = f64::from(frame.image().height().get());
        (x.get() >= 0.0 && y.get() >= 0.0 && x.get() < width && y.get() < height)
            .then_some(Self { x, y })
    }

    #[must_use]
    pub const fn x(self) -> FiniteF64 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> FiniteF64 {
        self.y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    x: FiniteF64,
    y: FiniteF64,
    width: FiniteF64,
    height: FiniteF64,
}

impl PixelRect {
    #[must_use]
    pub fn new(
        x: FiniteF64,
        y: FiniteF64,
        width: FiniteF64,
        height: FiniteF64,
        frame: &Frame,
    ) -> Option<Self> {
        let right = x.get() + width.get();
        let bottom = y.get() + height.get();
        (x.get() >= 0.0
            && y.get() >= 0.0
            && width.get() > 0.0
            && height.get() > 0.0
            && right.is_finite()
            && bottom.is_finite()
            && right <= f64::from(frame.image().width().get())
            && bottom <= f64::from(frame.image().height().get()))
        .then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    #[must_use]
    pub const fn x(self) -> FiniteF64 {
        self.x
    }
    #[must_use]
    pub const fn y(self) -> FiniteF64 {
        self.y
    }
    #[must_use]
    pub const fn width(self) -> FiniteF64 {
        self.width
    }
    #[must_use]
    pub const fn height(self) -> FiniteF64 {
        self.height
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PixelPointSet(Vec<PixelPoint>);

impl PixelPointSet {
    #[must_use]
    pub fn new(points: Vec<PixelPoint>) -> Option<Self> {
        (points.len() <= MAX_PIXEL_POINT_SET_ELEMENTS).then_some(Self(points))
    }

    #[must_use]
    pub fn points(&self) -> &[PixelPoint] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VisualizationGeometry {
    PixelRect(PixelRect),
    PixelPointSet(PixelPointSet),
}

impl VisualizationGeometry {
    #[must_use]
    pub const fn kind(&self) -> VisualizationGeometryKind {
        match self {
            Self::PixelRect(_) => VisualizationGeometryKind::PixelRect,
            Self::PixelPointSet(_) => VisualizationGeometryKind::PixelPointSet,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisualizationPrimitive {
    pub source_stage_id: StageId,
    pub semantic: VisualizationSemantic,
    pub geometry: VisualizationGeometry,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Visualization {
    #[default]
    None,
    Primitives(Vec<VisualizationPrimitive>),
}

// Cancellation and operator execution capabilities live here so domain clients do not
// depend on the inspection runtime.
use crate::id::{DecisionFieldId, ParameterFieldId};
use std::any::{Any, TypeId};
use std::marker::PhantomData;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug)]
pub struct CancellationTrigger {
    state: Arc<AtomicBool>,
}
#[derive(Clone, Debug)]
pub struct CancellationObserver {
    state: Arc<AtomicBool>,
}
impl CancellationTrigger {
    pub fn new() -> (Self, CancellationObserver) {
        let state = Arc::new(AtomicBool::new(false));
        (
            Self {
                state: Arc::clone(&state),
            },
            CancellationObserver { state },
        )
    }
    pub fn cancel(&self) {
        self.state.store(true, Ordering::Release);
    }
}
impl CancellationObserver {
    pub fn is_cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressionType {
    Bool,
    Int64,
    Float64,
    String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub struct ParameterPath {
    pub segments: Vec<ParameterPathSegment>,
}
impl ParameterPath {
    pub fn root() -> Self {
        Self::default()
    }
    pub fn with(mut self, segment: ParameterPathSegment) -> Self {
        self.segments.push(segment);
        self
    }
    pub fn with_index(self, index: usize) -> Option<Self> {
        Some(self.with(ParameterPathSegment::Index(u64::try_from(index).ok()?)))
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ParameterPathSegment {
    Field(ParameterFieldId),
    Index(u64),
    ReferenceStageId,
    ReferenceFieldId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameAccess {
    None,
    Required,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriorOutputInputDescriptor {
    pub input_id: String,
    pub expected_stage_output_type: StageOutputType,
    pub binding_parameter_path: ParameterPath,
    pub required: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArtifactType {
    Bool,
    Int64,
    Float64,
    String,
    Bytes,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedArtifactRequirement {
    pub artifact_kind: String,
    pub parameter_bindings: Vec<ParameterPath>,
    pub expected_type: ArtifactType,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InputContract {
    pub frame_access: FrameAccess,
    pub prior_outputs: Vec<PriorOutputInputDescriptor>,
    pub derived_artifacts: Vec<DerivedArtifactRequirement>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionFieldDescriptor {
    pub field_id: DecisionFieldId,
    pub output_field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputFieldDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeasurementDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
    pub unit: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefectDescriptor {
    pub defect_type: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VisualizationDescriptor {
    pub semantic: VisualizationSemantic,
    pub geometry_kind: VisualizationGeometryKind,
    pub coordinate_system: VisualizationCoordinateSystem,
    pub max_elements: usize,
}
impl VisualizationDescriptor {
    pub const MAX_POINT_ELEMENTS: usize = MAX_PIXEL_POINT_SET_ELEMENTS;
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputContract {
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
    pub measurements: Vec<MeasurementDescriptor>,
    pub defects: Vec<DefectDescriptor>,
    pub visualization: Vec<VisualizationDescriptor>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionErrorDescriptor {
    pub code: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionContract {
    pub error_codes: Vec<ExecutionErrorDescriptor>,
    pub determinism_contract: String,
    pub resource_contract: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancellationObservationMode {
    BoundedByWholeInvocation,
    Cooperative,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancellationContract {
    pub observation_mode: CancellationObservationMode,
    pub checkpoints: Vec<String>,
    pub max_work_between_checkpoints: String,
    pub max_cancel_latency: std::time::Duration,
    pub cleanup_contract: String,
}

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
impl<T> std::hash::Hash for ArtifactKey<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.kind, state);
        std::hash::Hash::hash(&self.artifact_type, state);
        std::hash::Hash::hash(&self.parameters, state);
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

impl std::fmt::Debug for DerivedArtifactDescriptor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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

    #[doc(hidden)]
    pub fn produce(
        &self,
        frame: &Frame,
        parameters: &[ArtifactParameter],
        cancellation: &CancellationObserver,
    ) -> ErasedArtifactOutcome {
        self.producer.produce(frame, parameters, cancellation)
    }

    #[doc(hidden)]
    pub fn rust_type_id(&self) -> TypeId {
        self.producer.rust_type_id()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundArtifactKey {
    pub artifact_kind: String,
    pub artifact_type: ArtifactType,
    pub parameters: Vec<ArtifactParameter>,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ErasedKey {
    pub(crate) kind: ArtifactKind,
    pub(crate) artifact_type: ArtifactType,
    pub(crate) parameters: Vec<ArtifactParameter>,
}
#[doc(hidden)]
pub struct ErasedArtifactRequest {
    pub(crate) key: ErasedKey,
    pub(crate) rust_type_id: TypeId,
}
impl ErasedArtifactRequest {
    fn typed<T: Any>(key: &ArtifactKey<T>) -> Self {
        Self {
            key: ErasedKey {
                kind: key.kind.clone(),
                artifact_type: key.artifact_type.clone(),
                parameters: key.parameters.clone(),
            },
            rust_type_id: TypeId::of::<T>(),
        }
    }

    #[must_use]
    pub fn kind(&self) -> &ArtifactKind {
        &self.key.kind
    }

    #[must_use]
    pub fn artifact_type(&self) -> &ArtifactType {
        &self.key.artifact_type
    }

    #[must_use]
    pub fn parameters(&self) -> &[ArtifactParameter] {
        &self.key.parameters
    }

    #[must_use]
    pub fn rust_type_id(&self) -> TypeId {
        self.rust_type_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorExecutionError {
    pub code: String,
    pub diagnostic: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum OperatorOutcome {
    Completed {
        output: StageOutput,
        measurements: Vec<Measurement>,
        defects: Vec<Defect>,
        visualization: Visualization,
    },
    Failed(OperatorExecutionError),
    Cancelled,
}
#[derive(Clone, Debug)]
pub struct BoundPriorOutput {
    pub input_id: String,
    pub output: Arc<StageOutput>,
}
pub trait ArtifactProvider {
    fn request_erased(
        &mut self,
        _request: ErasedArtifactRequest,
        _wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        panic!("artifact requests are unavailable")
    }
}
impl dyn ArtifactProvider + '_ {
    pub fn request<T: Any + Send + Sync>(
        &mut self,
        key: &ArtifactKey<T>,
        wrapper_error_code: &str,
    ) -> DerivedArtifactOutcome<T> {
        match self.request_erased(ErasedArtifactRequest::typed(key), wrapper_error_code) {
            ErasedArtifactOutcome::Completed(value) => DerivedArtifactOutcome::Completed(
                value
                    .downcast::<T>()
                    .expect("provider returned the wrong Rust artifact type"),
            ),
            ErasedArtifactOutcome::Failed(error) => DerivedArtifactOutcome::Failed(error),
            ErasedArtifactOutcome::Cancelled => DerivedArtifactOutcome::Cancelled,
        }
    }
}
pub struct OperatorExecutionContext<'a> {
    pub stage_id: &'a StageId,
    pub frame: Option<&'a Frame>,
    pub prior_outputs: &'a [BoundPriorOutput],
    pub artifacts: &'a mut dyn ArtifactProvider,
    pub cancellation: &'a CancellationObserver,
}
pub trait ExecutableOperator: Send + Sync {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome;
}

pub fn assert_output_contract(output: &StageOutput, contract: &OutputContract) {
    assert_eq!(
        output.output_type, contract.stage_output_type,
        "operator returned the wrong nominal StageOutput type"
    );
    assert_eq!(
        output.fields.len(),
        contract.stage_output_fields.len(),
        "operator returned the wrong StageOutput field count"
    );
    for (actual, expected) in output.fields.iter().zip(&contract.stage_output_fields) {
        assert_eq!(
            actual.field_id, expected.field_id,
            "operator returned StageOutput fields in the wrong order"
        );
        let actual_type = match actual.value {
            StageOutputValue::Bool(_) => ExpressionType::Bool,
            StageOutputValue::Int64(_) => ExpressionType::Int64,
            StageOutputValue::Float64(_) => ExpressionType::Float64,
            StageOutputValue::String(_) => ExpressionType::String,
        };
        assert_eq!(
            actual_type, expected.value_type,
            "operator returned a StageOutput field with the wrong value type"
        );
    }
}
pub fn assert_visualization_contract(
    visualization: &Visualization,
    stage_id: &StageId,
    contract: &OutputContract,
    frame: &Frame,
) {
    match visualization {
        Visualization::None => assert!(
            contract.visualization.is_empty(),
            "operator omitted declared visualization primitives"
        ),
        Visualization::Primitives(primitives) => {
            assert!(
                !primitives.is_empty(),
                "empty primitives must be Visualization::None"
            );
            assert_eq!(
                primitives.len(),
                contract.visualization.len(),
                "operator returned the wrong visualization primitive count"
            );
            for (primitive, descriptor) in primitives.iter().zip(&contract.visualization) {
                assert_eq!(
                    &primitive.source_stage_id, stage_id,
                    "visualization primitive has the wrong source StageId"
                );
                assert_eq!(
                    descriptor.coordinate_system,
                    VisualizationCoordinateSystem::FramePixelTopLeftV1,
                    "visualization descriptor uses the wrong coordinate system"
                );
                assert_eq!(
                    primitive.semantic, descriptor.semantic,
                    "visualization primitives are in the wrong semantic order"
                );
                assert_eq!(
                    primitive.geometry.kind(),
                    descriptor.geometry_kind,
                    "visualization primitive has the wrong geometry kind"
                );
                match &primitive.geometry {
                    VisualizationGeometry::PixelRect(rect) => {
                        assert_eq!(descriptor.max_elements, 1);
                        assert!(
                            PixelRect::new(rect.x(), rect.y(), rect.width(), rect.height(), frame)
                                .is_some(),
                            "visualization rectangle is outside the bound Frame"
                        );
                    }
                    VisualizationGeometry::PixelPointSet(points) => {
                        assert!(
                            points.points().len() <= descriptor.max_elements,
                            "visualization point set exceeds descriptor maximum"
                        );
                        for point in points.points() {
                            assert!(
                                PixelPoint::new(point.x(), point.y(), frame).is_some(),
                                "visualization point is outside the bound Frame"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};

    fn frame() -> Frame {
        Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(4, 3, vec![0; 36]).unwrap(),
        )
    }

    #[test]
    fn cancellation_capabilities_share_one_way_state() {
        let (trigger, observer) = CancellationTrigger::new();
        let clone = observer.clone();
        assert!(!observer.is_cancelled());
        trigger.cancel();
        assert!(observer.is_cancelled());
        assert!(clone.is_cancelled());
    }

    #[test]
    fn finite_values_preserve_bits_and_reject_non_finite_values() {
        assert_eq!(
            FiniteF64::new(-0.0).unwrap().get().to_bits(),
            (-0.0f64).to_bits()
        );
        assert!(FiniteF64::new(f64::NAN).is_none());
        assert!(FiniteF64::new(f64::INFINITY).is_none());
    }

    #[test]
    fn pixel_values_enforce_frame_and_capacity_bounds() {
        let frame = frame();
        let finite = |value| FiniteF64::new(value).unwrap();
        assert!(
            PixelRect::new(finite(0.0), finite(0.0), finite(4.0), finite(3.0), &frame).is_some()
        );
        assert!(
            PixelRect::new(finite(3.0), finite(0.0), finite(2.0), finite(1.0), &frame).is_none()
        );
        let point = PixelPoint::new(finite(0.0), finite(0.0), &frame).unwrap();
        assert!(PixelPointSet::new(vec![point; MAX_PIXEL_POINT_SET_ELEMENTS]).is_some());
        assert!(PixelPointSet::new(vec![point; MAX_PIXEL_POINT_SET_ELEMENTS + 1]).is_none());
    }
}
