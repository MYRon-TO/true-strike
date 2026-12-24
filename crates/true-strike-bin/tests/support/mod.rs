//! Helpers shared by bin-owned composition integration tests.

use std::{fs, io, path::Path};
use true_strike_application::camera::adapter::{CameraDeviceSummary, CameraEnumerationError};
pub type Enumeration = Result<Vec<CameraDeviceSummary>, CameraEnumerationError>;
pub fn cameras() -> Enumeration {
    Ok(vec![CameraDeviceSummary {
        device_id: "camera-0".into(),
        display_name: "Fake".into(),
    }])
}

#[derive(Debug, Eq, PartialEq)]
pub struct SmallRgbImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn rgb_by_coordinate(
    width: u32,
    height: u32,
    pixel: impl Fn(u32, u32) -> [u8; 3],
) -> SmallRgbImage {
    let capacity = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(3))
        .expect("test image dimensions overflow");
    let mut data = Vec::with_capacity(capacity);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&pixel(x, y));
        }
    }
    SmallRgbImage {
        width,
        height,
        pixels: data,
    }
}

pub fn temp_directory() -> tempfile::TempDir {
    tempfile::tempdir().expect("create test temporary directory")
}

pub fn write_utf8(path: impl AsRef<Path>, contents: &str) -> io::Result<()> {
    fs::write(path, contents.as_bytes())
}
