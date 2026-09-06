//! Strict, bounded Netpbm input used only by qualification tooling.

use crate::domain::{
    frame::Rgb8Image,
    limits::{MAX_FRAME_HEIGHT, MAX_FRAME_PIXELS, MAX_FRAME_WIDTH, MAX_RGB_FRAME_BYTES},
};
use std::{fs, io::Read, path::Path};

pub const MAX_IMAGE_WIDTH: u32 = MAX_FRAME_WIDTH as u32;
pub const MAX_IMAGE_HEIGHT: u32 = MAX_FRAME_HEIGHT as u32;
pub const MAX_PIXEL_COUNT: usize = MAX_FRAME_PIXELS as usize;
pub const MAX_RGB_PAYLOAD_BYTES: usize = MAX_RGB_FRAME_BYTES as usize;
pub const MAX_HEADER_BYTES: usize = 64;
pub const MAX_NETPBM_FILE_BYTES: u64 = MAX_RGB_FRAME_BYTES + MAX_HEADER_BYTES as u64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NetpbmError {
    InvalidHeader,
    UnsupportedMagic,
    InvalidDimensions,
    InvalidMaxval,
    PayloadLength,
    ImageRejected,
}

/// Reads a qualification image only after its filesystem size is known to be bounded.
pub fn read_netpbm(path: &Path) -> Result<Vec<u8>, std::io::Error> {
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX_NETPBM_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Netpbm file exceeds bounded maximum",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)?
        .take(MAX_NETPBM_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_NETPBM_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Netpbm file grew beyond bounded maximum",
        ));
    }
    Ok(bytes)
}

pub fn parse_netpbm(bytes: &[u8]) -> Result<Rgb8Image, NetpbmError> {
    if bytes.len() as u64 > MAX_NETPBM_FILE_BYTES {
        return Err(NetpbmError::PayloadLength);
    }
    let mut cursor = 0;
    let magic = token(bytes, &mut cursor)?;
    let channels = match magic {
        b"P5" => 1_usize,
        b"P6" => 3,
        _ => return Err(NetpbmError::UnsupportedMagic),
    };
    let width = parse_u32(token(bytes, &mut cursor)?)?;
    let height = parse_u32(token(bytes, &mut cursor)?)?;
    if width == 0 || height == 0 || width > MAX_IMAGE_WIDTH || height > MAX_IMAGE_HEIGHT {
        return Err(NetpbmError::InvalidDimensions);
    }
    if token(bytes, &mut cursor)? != b"255" {
        return Err(NetpbmError::InvalidMaxval);
    }
    // Binary Netpbm requires exactly one whitespace byte before the raster.
    if cursor >= bytes.len() || !bytes[cursor].is_ascii_whitespace() {
        return Err(NetpbmError::InvalidHeader);
    }
    cursor += 1;
    if cursor > MAX_HEADER_BYTES {
        return Err(NetpbmError::InvalidHeader);
    }
    let pixels = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(NetpbmError::InvalidDimensions)?;
    if pixels > MAX_PIXEL_COUNT {
        return Err(NetpbmError::InvalidDimensions);
    }
    let expected = pixels
        .checked_mul(channels)
        .ok_or(NetpbmError::InvalidDimensions)?;
    if expected > MAX_RGB_PAYLOAD_BYTES {
        return Err(NetpbmError::PayloadLength);
    }
    if bytes.len().checked_sub(cursor) != Some(expected) {
        return Err(NetpbmError::PayloadLength);
    }
    let rgb = if channels == 3 {
        bytes[cursor..].to_vec()
    } else {
        bytes[cursor..].iter().flat_map(|&v| [v, v, v]).collect()
    };
    Rgb8Image::try_from_packed_bytes(width, height, rgb).map_err(|_| NetpbmError::ImageRejected)
}

fn token<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], NetpbmError> {
    while *cursor < bytes.len() && bytes[*cursor].is_ascii_whitespace() {
        *cursor += 1;
    }
    if *cursor >= bytes.len() || bytes[*cursor] == b'#' {
        return Err(NetpbmError::InvalidHeader);
    }
    let start = *cursor;
    while *cursor < bytes.len() && !bytes[*cursor].is_ascii_whitespace() {
        *cursor += 1;
    }
    (start < *cursor)
        .then_some(&bytes[start..*cursor])
        .ok_or(NetpbmError::InvalidHeader)
}

fn parse_u32(value: &[u8]) -> Result<u32, NetpbmError> {
    if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
        return Err(NetpbmError::InvalidDimensions);
    }
    std::str::from_utf8(value)
        .ok()
        .and_then(|v| v.parse().ok())
        .ok_or(NetpbmError::InvalidDimensions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_p5_and_p6_to_canonical_rgb() {
        let p5 = parse_netpbm(b"P5\n2 1\n255\n\x01\x02").unwrap();
        assert_eq!(p5.pixels(), &[1, 1, 1, 2, 2, 2]);
        let p6 = parse_netpbm(b"P6\n1 1\n255\n\x01\x02\x03").unwrap();
        assert_eq!(p6.pixels(), &[1, 2, 3]);
    }

    #[test]
    fn rejects_magic_dimensions_maxval_and_non_exact_payload() {
        assert_eq!(
            parse_netpbm(b"P4\n1 1\n255\n\0"),
            Err(NetpbmError::UnsupportedMagic)
        );
        assert_eq!(
            parse_netpbm(b"P6\n0 1\n255\n"),
            Err(NetpbmError::InvalidDimensions)
        );
        assert_eq!(
            parse_netpbm(b"P6\n1 1\n256\n\0\0\0"),
            Err(NetpbmError::InvalidMaxval)
        );
        assert_eq!(
            parse_netpbm(b"P6\n1 1\n255\n\0\0"),
            Err(NetpbmError::PayloadLength)
        );
        assert_eq!(
            parse_netpbm(b"P6\n1 1\n255\n\0\0\0\0"),
            Err(NetpbmError::PayloadLength)
        );
    }

    #[test]
    fn rejects_oversized_declarations_and_files_before_copying() {
        assert_eq!(
            parse_netpbm(b"P6\n1281 1\n255\n"),
            Err(NetpbmError::InvalidDimensions)
        );
        assert_eq!(
            parse_netpbm(&vec![b' '; MAX_NETPBM_FILE_BYTES as usize + 1]),
            Err(NetpbmError::PayloadLength)
        );
    }

    #[test]
    fn accepts_exact_maximum_dimensions_and_file_read_boundaries() {
        let mut bytes = b"P6\n1280 720\n255\n".to_vec();
        bytes.resize(bytes.len() + MAX_RGB_PAYLOAD_BYTES, 0);
        let image = parse_netpbm(&bytes).unwrap();
        assert_eq!(image.width().get(), MAX_IMAGE_WIDTH);
        assert_eq!(image.height().get(), MAX_IMAGE_HEIGHT);

        let dir = tempfile::tempdir().unwrap();
        let exact = dir.path().join("exact.ppm");
        fs::write(&exact, vec![0; MAX_NETPBM_FILE_BYTES as usize]).unwrap();
        assert_eq!(
            read_netpbm(&exact).unwrap().len() as u64,
            MAX_NETPBM_FILE_BYTES
        );
        let oversized = dir.path().join("oversized.ppm");
        fs::write(&oversized, vec![0; MAX_NETPBM_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(
            read_netpbm(&oversized).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
