//! Geometry values shared across image-processing domains.

/// A rectangle expressed in normalized frame coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedRoi {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
