//! Bounded encoding for shape templates.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::borrow::Cow;

use super::template::{
    COORDINATE_SYSTEM, EdgePoint, MAX_CANONICAL_HEIGHT, MAX_CANONICAL_WIDTH, MAX_EDGE_POINTS,
    ShapeTemplate, TEMPLATE_FORMAT_VERSION, TemplateError,
};

pub const MAX_POINT_DATA_BYTES: usize = 32_768;
pub const MAX_POINT_DATA_BASE64_LEN: usize = 43_692;
// Maximum compact JSON length of the complete seven-field template object.
pub const MAX_TEMPLATE_PARAMETER_ENCODED_LEN: usize =
    compact_parameter_len(1, 4, 3, 4, MAX_POINT_DATA_BASE64_LEN);

/// Scheme-neutral representation of the seven-field shape-template wire payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EncodedShapeTemplate<'a> {
    pub template_format_version: i64,
    pub canonical_width: i64,
    pub canonical_height: i64,
    pub coordinate_system: Cow<'a, str>,
    pub element_count: i64,
    pub point_data_base64: Cow<'a, str>,
    pub integrity_crc32: Cow<'a, str>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TemplateCodecError {
    NotObject,
    WrongFieldLayout,
    WrongFieldType,
    UnknownVersion,
    UnknownCoordinateSystem,
    InvalidDimension,
    InvalidElementCount,
    ElementCountExceeded,
    Base64TextTooLong,
    InvalidBase64,
    PointDataLengthMismatch,
    InvalidCrcText,
    IntegrityMismatch,
    InvalidTemplate(TemplateError),
}

const fn compact_parameter_len(
    version_digits: usize,
    width_digits: usize,
    height_digits: usize,
    count_digits: usize,
    point_text_len: usize,
) -> usize {
    let key_bytes = "template_format_version".len()
        + "canonical_width".len()
        + "canonical_height".len()
        + "coordinate_system".len()
        + "element_count".len()
        + "point_data_base64".len()
        + "integrity_crc32".len();
    // Braces, six commas, and seven pairs of key quotes plus colons.
    let structure_bytes = 2 + 6 + key_bytes + 7 * 3;
    structure_bytes
        + version_digits
        + width_digits
        + height_digits
        + count_digits
        + (COORDINATE_SYSTEM.len() + 2)
        + (point_text_len + 2)
        + (8 + 2)
}

pub fn encoded_parameter_len(template: &ShapeTemplate) -> usize {
    compact_parameter_len(
        TEMPLATE_FORMAT_VERSION.to_string().len(),
        template.canonical_width().to_string().len(),
        template.canonical_height().to_string().len(),
        template.element_count().to_string().len(),
        (template.edge_points().len() * 4).div_ceil(3) * 4,
    )
}

pub fn encode(
    template: &ShapeTemplate,
) -> Result<EncodedShapeTemplate<'static>, TemplateCodecError> {
    template
        .validate()
        .map_err(TemplateCodecError::InvalidTemplate)?;
    let mut raw = Vec::with_capacity(template.edge_points().len() * 4);
    for point in template.edge_points() {
        raw.extend_from_slice(&point.x.to_le_bytes());
        raw.extend_from_slice(&point.y.to_le_bytes());
    }
    let point_data_base64 = STANDARD.encode(raw);
    debug_assert!(point_data_base64.len() <= MAX_POINT_DATA_BASE64_LEN);
    debug_assert!(encoded_parameter_len(template) <= MAX_TEMPLATE_PARAMETER_ENCODED_LEN);
    Ok(EncodedShapeTemplate {
        template_format_version: i64::from(TEMPLATE_FORMAT_VERSION),
        canonical_width: i64::from(template.canonical_width()),
        canonical_height: i64::from(template.canonical_height()),
        coordinate_system: Cow::Borrowed(COORDINATE_SYSTEM),
        element_count: i64::from(template.element_count()),
        point_data_base64: Cow::Owned(point_data_base64),
        integrity_crc32: Cow::Owned(format!("{:08x}", template.integrity_crc32())),
    })
}

pub fn decode(value: &EncodedShapeTemplate<'_>) -> Result<ShapeTemplate, TemplateCodecError> {
    if value.template_format_version != i64::from(TEMPLATE_FORMAT_VERSION) {
        return Err(TemplateCodecError::UnknownVersion);
    }
    if value.coordinate_system != COORDINATE_SYSTEM {
        return Err(TemplateCodecError::UnknownCoordinateSystem);
    }
    let width =
        u16::try_from(value.canonical_width).map_err(|_| TemplateCodecError::InvalidDimension)?;
    let height =
        u16::try_from(value.canonical_height).map_err(|_| TemplateCodecError::InvalidDimension)?;
    if width == 0 || width > MAX_CANONICAL_WIDTH || height == 0 || height > MAX_CANONICAL_HEIGHT {
        return Err(TemplateCodecError::InvalidDimension);
    }
    let count = usize::try_from(value.element_count)
        .map_err(|_| TemplateCodecError::InvalidElementCount)?;
    if count > MAX_EDGE_POINTS {
        return Err(TemplateCodecError::ElementCountExceeded);
    }
    let point_data = &value.point_data_base64;
    if point_data.len() > MAX_POINT_DATA_BASE64_LEN {
        return Err(TemplateCodecError::Base64TextTooLong);
    }
    let expected_bytes = count
        .checked_mul(4)
        .filter(|&n| n <= MAX_POINT_DATA_BYTES)
        .ok_or(TemplateCodecError::ElementCountExceeded)?;
    let expected_text = expected_bytes.div_ceil(3) * 4;
    if point_data.len() != expected_text {
        return Err(TemplateCodecError::PointDataLengthMismatch);
    }
    if point_data.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return Err(TemplateCodecError::InvalidBase64);
    }
    let padding = (3 - expected_bytes % 3) % 3;
    let unpadded_len = point_data.len() - padding;
    if point_data.as_bytes()[..unpadded_len].contains(&b'=')
        || !point_data.as_bytes()[unpadded_len..]
            .iter()
            .all(|&byte| byte == b'=')
    {
        return Err(TemplateCodecError::InvalidBase64);
    }
    let raw = STANDARD
        .decode(point_data.as_bytes())
        .map_err(|_| TemplateCodecError::InvalidBase64)?;
    if raw.len() != expected_bytes {
        return Err(TemplateCodecError::PointDataLengthMismatch);
    }
    if STANDARD.encode(&raw) != *point_data {
        return Err(TemplateCodecError::InvalidBase64);
    }
    let crc_text = &value.integrity_crc32;
    if crc_text.len() != 8
        || !crc_text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(TemplateCodecError::InvalidCrcText);
    }
    let crc = u32::from_str_radix(crc_text, 16).map_err(|_| TemplateCodecError::InvalidCrcText)?;
    let points = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| EdgePoint {
            x: u16::from_le_bytes([bytes[0], bytes[1]]),
            y: u16::from_le_bytes([bytes[2], bytes[3]]),
        })
        .collect();
    ShapeTemplate::from_encoded(width, height, points, crc).map_err(|error| match error {
        TemplateError::IntegrityMismatch => TemplateCodecError::IntegrityMismatch,
        other => TemplateCodecError::InvalidTemplate(other),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(count: usize) -> ShapeTemplate {
        ShapeTemplate::new(
            1280,
            720,
            (0..count)
                .map(|i| EdgePoint {
                    x: (i % 1280) as u16,
                    y: (i / 1280) as u16,
                })
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn golden_vector_reencoding_and_maximum_bound_are_stable() {
        let encoded = encode(&template(32)).unwrap();
        assert_eq!(
            encoded.point_data_base64,
            "AAAAAAEAAAACAAAAAwAAAAQAAAAFAAAABgAAAAcAAAAIAAAACQAAAAoAAAALAAAADAAAAA0AAAAOAAAADwAAABAAAAARAAAAEgAAABMAAAAUAAAAFQAAABYAAAAXAAAAGAAAABkAAAAaAAAAGwAAABwAAAAdAAAAHgAAAB8AAAA="
        );
        assert_eq!(encoded.integrity_crc32, "7d09b8c0");
        assert_eq!(decode(&encoded).unwrap(), template(32));
        let maximum = template(MAX_EDGE_POINTS);
        assert_eq!(decode(&encode(&maximum).unwrap()).unwrap(), maximum);
        assert_eq!(
            encoded_parameter_len(&maximum),
            MAX_TEMPLATE_PARAMETER_ENCODED_LEN
        );
    }

    #[test]
    fn declarations_are_rejected_before_base64_allocation() {
        let mut encoded = encode(&template(32)).unwrap();
        encoded.element_count = -1;
        assert_eq!(
            decode(&encoded),
            Err(TemplateCodecError::InvalidElementCount)
        );
        encoded.element_count = 8193;
        encoded.point_data_base64 = "A".repeat(MAX_POINT_DATA_BASE64_LEN + 1).into();
        assert_eq!(
            decode(&encoded),
            Err(TemplateCodecError::ElementCountExceeded)
        );
        encoded.element_count = 32;
        assert_eq!(decode(&encoded), Err(TemplateCodecError::Base64TextTooLong));
        encoded.canonical_width = 1281;
        assert_eq!(decode(&encoded), Err(TemplateCodecError::InvalidDimension));
    }

    #[test]
    fn version_coordinate_count_base64_and_crc_error_order_is_stable() {
        let base = encode(&template(32)).unwrap();
        let mut bad = base.clone();
        bad.template_format_version = 2;
        bad.coordinate_system = "other".into();
        assert_eq!(decode(&bad), Err(TemplateCodecError::UnknownVersion));
        bad.template_format_version = 1;
        assert_eq!(
            decode(&bad),
            Err(TemplateCodecError::UnknownCoordinateSystem)
        );
        let mut bad = base.clone();
        bad.element_count = 33;
        assert_eq!(
            decode(&bad),
            Err(TemplateCodecError::PointDataLengthMismatch)
        );
        let mut bad = base;
        bad.integrity_crc32 = "ABCDEF00".into();
        assert_eq!(decode(&bad), Err(TemplateCodecError::InvalidCrcText));
    }
}
