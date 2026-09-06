//! Neutral values shared by scheme configuration and inspection execution.

use crate::domain::{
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};

    fn frame() -> Frame {
        Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(4, 3, vec![0; 36]).unwrap(),
        )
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
