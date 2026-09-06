//! Immutable, validated shape-template logical values.

use crate::domain::limits::{MAX_FRAME_HEIGHT, MAX_FRAME_PIXELS, MAX_FRAME_WIDTH};

pub const TEMPLATE_FORMAT_VERSION: u16 = 1;
pub const COORDINATE_SYSTEM: &str = "roi_pixel_top_left_v1";
pub const MAX_CANONICAL_WIDTH: u16 = MAX_FRAME_WIDTH as u16;
pub const MAX_CANONICAL_HEIGHT: u16 = MAX_FRAME_HEIGHT as u16;
pub const MAX_TEMPLATE_PIXELS: usize = MAX_FRAME_PIXELS as usize;
pub const MIN_EDGE_POINTS: usize = 32;
pub const MAX_EDGE_POINTS: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EdgePoint {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeTemplate {
    canonical_width: u16,
    canonical_height: u16,
    edge_points: Vec<EdgePoint>,
    integrity_crc32: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemplateError {
    InvalidWidth,
    InvalidHeight,
    PixelCountExceeded,
    TooFewEdgePoints,
    TooManyEdgePoints,
    PointOutOfBounds,
    PointsNotStrictlyOrdered,
    IntegrityMismatch,
}

impl ShapeTemplate {
    pub fn new(
        canonical_width: u16,
        canonical_height: u16,
        edge_points: Vec<EdgePoint>,
    ) -> Result<Self, TemplateError> {
        validate(canonical_width, canonical_height, &edge_points)?;
        let integrity_crc32 = calculate_integrity(canonical_width, canonical_height, &edge_points);
        Ok(Self {
            canonical_width,
            canonical_height,
            edge_points,
            integrity_crc32,
        })
    }

    pub(crate) fn from_encoded(
        canonical_width: u16,
        canonical_height: u16,
        edge_points: Vec<EdgePoint>,
        integrity_crc32: u32,
    ) -> Result<Self, TemplateError> {
        if calculate_integrity(canonical_width, canonical_height, &edge_points) != integrity_crc32 {
            return Err(TemplateError::IntegrityMismatch);
        }
        validate(canonical_width, canonical_height, &edge_points)?;
        Ok(Self {
            canonical_width,
            canonical_height,
            edge_points,
            integrity_crc32,
        })
    }

    pub const fn canonical_width(&self) -> u16 {
        self.canonical_width
    }
    pub const fn canonical_height(&self) -> u16 {
        self.canonical_height
    }
    pub fn edge_points(&self) -> &[EdgePoint] {
        &self.edge_points
    }
    pub fn element_count(&self) -> u32 {
        self.edge_points.len() as u32
    }
    pub const fn integrity_crc32(&self) -> u32 {
        self.integrity_crc32
    }

    pub fn validate(&self) -> Result<(), TemplateError> {
        validate(
            self.canonical_width,
            self.canonical_height,
            &self.edge_points,
        )?;
        if calculate_integrity(
            self.canonical_width,
            self.canonical_height,
            &self.edge_points,
        ) != self.integrity_crc32
        {
            return Err(TemplateError::IntegrityMismatch);
        }
        Ok(())
    }
}

pub(crate) fn calculate_integrity(width: u16, height: u16, points: &[EdgePoint]) -> u32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(b"TSST");
    // The format version has the same fixed u16 little-endian width as dimensions.
    crc.update(&TEMPLATE_FORMAT_VERSION.to_le_bytes());
    crc.update(&width.to_le_bytes());
    crc.update(&height.to_le_bytes());
    crc.update(COORDINATE_SYSTEM.as_bytes());
    crc.update(&(points.len() as u32).to_le_bytes());
    for point in points {
        crc.update(&point.x.to_le_bytes());
        crc.update(&point.y.to_le_bytes());
    }
    crc.finalize()
}

fn validate(width: u16, height: u16, points: &[EdgePoint]) -> Result<(), TemplateError> {
    if width == 0 || width > MAX_CANONICAL_WIDTH {
        return Err(TemplateError::InvalidWidth);
    }
    if height == 0 || height > MAX_CANONICAL_HEIGHT {
        return Err(TemplateError::InvalidHeight);
    }
    if usize::from(width)
        .checked_mul(usize::from(height))
        .filter(|&n| n <= MAX_TEMPLATE_PIXELS)
        .is_none()
    {
        return Err(TemplateError::PixelCountExceeded);
    }
    if points.len() < MIN_EDGE_POINTS {
        return Err(TemplateError::TooFewEdgePoints);
    }
    if points.len() > MAX_EDGE_POINTS {
        return Err(TemplateError::TooManyEdgePoints);
    }
    let mut previous = None;
    for &point in points {
        if point.x >= width || point.y >= height {
            return Err(TemplateError::PointOutOfBounds);
        }
        if previous.is_some_and(|p: EdgePoint| (point.y, point.x) <= (p.y, p.x)) {
            return Err(TemplateError::PointsNotStrictlyOrdered);
        }
        previous = Some(point);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(count: usize, width: u16) -> Vec<EdgePoint> {
        (0..count)
            .map(|i| EdgePoint {
                x: (i % usize::from(width)) as u16,
                y: (i / usize::from(width)) as u16,
            })
            .collect()
    }

    #[test]
    fn accepts_minimum_maximum_and_boundary_coordinates() {
        assert!(ShapeTemplate::new(32, 1, points(32, 32)).is_ok());
        let template = ShapeTemplate::new(1280, 720, points(8192, 1280)).unwrap();
        assert_eq!(template.element_count(), 8192);
        let mut boundary = points(31, 1280);
        boundary.push(EdgePoint { x: 1279, y: 719 });
        assert!(ShapeTemplate::new(1280, 720, boundary).is_ok());
    }

    #[test]
    fn rejects_degenerate_unsorted_duplicate_and_out_of_bounds() {
        assert_eq!(
            ShapeTemplate::new(32, 1, points(31, 32)),
            Err(TemplateError::TooFewEdgePoints)
        );
        let mut bad = points(32, 32);
        bad.swap(0, 1);
        assert_eq!(
            ShapeTemplate::new(32, 1, bad),
            Err(TemplateError::PointsNotStrictlyOrdered)
        );
        let mut bad = points(32, 32);
        bad[1] = bad[0];
        assert_eq!(
            ShapeTemplate::new(32, 1, bad),
            Err(TemplateError::PointsNotStrictlyOrdered)
        );
        let mut bad = points(32, 32);
        bad[31].x = 32;
        assert_eq!(
            ShapeTemplate::new(32, 1, bad),
            Err(TemplateError::PointOutOfBounds)
        );
    }

    #[test]
    fn rejects_empty_oversized_dimensions_and_point_count_with_stable_errors() {
        assert_eq!(
            ShapeTemplate::new(32, 1, vec![]),
            Err(TemplateError::TooFewEdgePoints)
        );
        assert_eq!(
            ShapeTemplate::new(0, 1, points(32, 32)),
            Err(TemplateError::InvalidWidth)
        );
        assert_eq!(
            ShapeTemplate::new(32, 0, points(32, 32)),
            Err(TemplateError::InvalidHeight)
        );
        assert_eq!(
            ShapeTemplate::new(1281, 1, points(32, 1281)),
            Err(TemplateError::InvalidWidth)
        );
        assert_eq!(
            ShapeTemplate::new(32, 721, points(32, 32)),
            Err(TemplateError::InvalidHeight)
        );
        assert_eq!(
            ShapeTemplate::new(1280, 720, points(8193, 1280)),
            Err(TemplateError::TooManyEdgePoints)
        );
    }
}
