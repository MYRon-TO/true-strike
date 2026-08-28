//! Bounded `ParameterValue` encoding for shape templates.

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::scheme::ParameterValue;

use super::template::{
    COORDINATE_SYSTEM, EdgePoint, MAX_CANONICAL_HEIGHT, MAX_CANONICAL_WIDTH, MAX_EDGE_POINTS,
    ShapeTemplate, TEMPLATE_FORMAT_VERSION, TemplateError,
};

pub const MAX_POINT_DATA_BYTES: usize = 32_768;
pub const MAX_POINT_DATA_BASE64_LEN: usize = 43_692;
// Maximum compact JSON length of the complete seven-field template object.
pub const MAX_TEMPLATE_PARAMETER_ENCODED_LEN: usize =
    compact_parameter_len(1, 4, 3, 4, MAX_POINT_DATA_BASE64_LEN);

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

pub fn encode(template: &ShapeTemplate) -> Result<ParameterValue, TemplateCodecError> {
    template
        .validate()
        .map_err(TemplateCodecError::InvalidTemplate)?;
    let mut raw = Vec::with_capacity(template.edge_points().len() * 4);
    for point in template.edge_points() {
        raw.extend_from_slice(&point.x.to_le_bytes());
        raw.extend_from_slice(&point.y.to_le_bytes());
    }
    let point_data = STANDARD.encode(raw);
    debug_assert!(point_data.len() <= MAX_POINT_DATA_BASE64_LEN);
    debug_assert!(encoded_parameter_len(template) <= MAX_TEMPLATE_PARAMETER_ENCODED_LEN);
    Ok(ParameterValue::Object(vec![
        (
            "template_format_version".into(),
            ParameterValue::Int64(i64::from(TEMPLATE_FORMAT_VERSION)),
        ),
        (
            "canonical_width".into(),
            ParameterValue::Int64(i64::from(template.canonical_width())),
        ),
        (
            "canonical_height".into(),
            ParameterValue::Int64(i64::from(template.canonical_height())),
        ),
        (
            "coordinate_system".into(),
            ParameterValue::String(COORDINATE_SYSTEM.into()),
        ),
        (
            "element_count".into(),
            ParameterValue::Int64(i64::from(template.element_count())),
        ),
        (
            "point_data_base64".into(),
            ParameterValue::String(point_data),
        ),
        (
            "integrity_crc32".into(),
            ParameterValue::String(format!("{:08x}", template.integrity_crc32())),
        ),
    ]))
}

pub fn decode(value: &ParameterValue) -> Result<ShapeTemplate, TemplateCodecError> {
    let ParameterValue::Object(fields) = value else {
        return Err(TemplateCodecError::NotObject);
    };
    const NAMES: [&str; 7] = [
        "template_format_version",
        "canonical_width",
        "canonical_height",
        "coordinate_system",
        "element_count",
        "point_data_base64",
        "integrity_crc32",
    ];
    if fields.len() != NAMES.len()
        || fields
            .iter()
            .zip(NAMES)
            .any(|((name, _), expected)| name != expected)
    {
        return Err(TemplateCodecError::WrongFieldLayout);
    }
    let ints = [
        as_int(&fields[0].1)?,
        as_int(&fields[1].1)?,
        as_int(&fields[2].1)?,
        as_int(&fields[4].1)?,
    ];
    let coordinate_system = as_string(&fields[3].1)?;
    let point_data = as_string(&fields[5].1)?;
    let crc_text = as_string(&fields[6].1)?;

    if ints[0] != i64::from(TEMPLATE_FORMAT_VERSION) {
        return Err(TemplateCodecError::UnknownVersion);
    }
    if coordinate_system != COORDINATE_SYSTEM {
        return Err(TemplateCodecError::UnknownCoordinateSystem);
    }
    let width = u16::try_from(ints[1]).map_err(|_| TemplateCodecError::InvalidDimension)?;
    let height = u16::try_from(ints[2]).map_err(|_| TemplateCodecError::InvalidDimension)?;
    if width == 0 || width > MAX_CANONICAL_WIDTH || height == 0 || height > MAX_CANONICAL_HEIGHT {
        return Err(TemplateCodecError::InvalidDimension);
    }
    let count = usize::try_from(ints[3]).map_err(|_| TemplateCodecError::InvalidElementCount)?;
    if count > MAX_EDGE_POINTS {
        return Err(TemplateCodecError::ElementCountExceeded);
    }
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
        .decode(point_data)
        .map_err(|_| TemplateCodecError::InvalidBase64)?;
    if raw.len() != expected_bytes {
        return Err(TemplateCodecError::PointDataLengthMismatch);
    }
    if STANDARD.encode(&raw) != point_data {
        return Err(TemplateCodecError::InvalidBase64);
    }
    if crc_text.len() != 8
        || !crc_text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(TemplateCodecError::InvalidCrcText);
    }
    let crc = u32::from_str_radix(crc_text, 16).map_err(|_| TemplateCodecError::InvalidCrcText)?;
    let points = raw
        .chunks_exact(4)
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

fn as_int(value: &ParameterValue) -> Result<i64, TemplateCodecError> {
    if let ParameterValue::Int64(value) = value {
        Ok(*value)
    } else {
        Err(TemplateCodecError::WrongFieldType)
    }
}
fn as_string(value: &ParameterValue) -> Result<&str, TemplateCodecError> {
    if let ParameterValue::String(value) = value {
        Ok(value)
    } else {
        Err(TemplateCodecError::WrongFieldType)
    }
}

#[cfg(test)]
mod tests {
    use super::super::template::calculate_integrity;
    use super::*;

    fn points(count: usize) -> Vec<EdgePoint> {
        (0..count)
            .map(|i| EdgePoint {
                x: (i % 1280) as u16,
                y: (i / 1280) as u16,
            })
            .collect()
    }
    fn template(count: usize) -> ShapeTemplate {
        ShapeTemplate::new(1280, 720, points(count)).unwrap()
    }
    fn field_mut(value: &mut ParameterValue, index: usize) -> &mut ParameterValue {
        let ParameterValue::Object(fields) = value else {
            unreachable!()
        };
        &mut fields[index].1
    }
    fn set_raw(value: &mut ParameterValue, raw: &[u8], count: usize, reseal: bool) {
        *field_mut(value, 4) = ParameterValue::Int64(count as i64);
        *field_mut(value, 5) = ParameterValue::String(STANDARD.encode(raw));
        if reseal {
            let decoded_points = raw
                .chunks_exact(4)
                .map(|b| EdgePoint {
                    x: u16::from_le_bytes([b[0], b[1]]),
                    y: u16::from_le_bytes([b[2], b[3]]),
                })
                .collect::<Vec<_>>();
            *field_mut(value, 6) = ParameterValue::String(format!(
                "{:08x}",
                calculate_integrity(1280, 720, &decoded_points)
            ));
        }
    }

    #[test]
    fn golden_vector_reencoding_and_maximum_bound_are_stable() {
        let minimum = template(32);
        let encoded = encode(&minimum).unwrap();
        let ParameterValue::Object(fields) = &encoded else {
            unreachable!()
        };
        assert_eq!(fields[5].1, ParameterValue::String("AAAAAAEAAAACAAAAAwAAAAQAAAAFAAAABgAAAAcAAAAIAAAACQAAAAoAAAALAAAADAAAAA0AAAAOAAAADwAAABAAAAARAAAAEgAAABMAAAAUAAAAFQAAABYAAAAXAAAAGAAAABkAAAAaAAAAGwAAABwAAAAdAAAAHgAAAB8AAAA=".into()));
        assert_eq!(fields[6].1, ParameterValue::String("7d09b8c0".into()));
        assert_eq!(encode(&decode(&encoded).unwrap()).unwrap(), encoded);
        let maximum = template(MAX_EDGE_POINTS);
        assert_eq!(decode(&encode(&maximum).unwrap()).unwrap(), maximum);
        assert_eq!(
            encoded_parameter_len(&maximum),
            MAX_TEMPLATE_PARAMETER_ENCODED_LEN
        );
    }

    #[test]
    fn rejects_field_layout_types_version_and_coordinate_system_with_stable_first_error() {
        assert_eq!(
            decode(&ParameterValue::Null),
            Err(TemplateCodecError::NotObject)
        );
        let base = encode(&template(32)).unwrap();
        let mut bad = base.clone();
        let ParameterValue::Object(fields) = &mut bad else {
            unreachable!()
        };
        fields.swap(0, 1);
        assert_eq!(decode(&bad), Err(TemplateCodecError::WrongFieldLayout));
        let mut bad = base.clone();
        *field_mut(&mut bad, 0) = ParameterValue::String("1".into());
        assert_eq!(decode(&bad), Err(TemplateCodecError::WrongFieldType));
        let mut bad = base.clone();
        *field_mut(&mut bad, 0) = ParameterValue::Int64(2);
        assert_eq!(decode(&bad), Err(TemplateCodecError::UnknownVersion));
        let mut bad = base;
        *field_mut(&mut bad, 3) = ParameterValue::String("other".into());
        assert_eq!(
            decode(&bad),
            Err(TemplateCodecError::UnknownCoordinateSystem)
        );
    }

    #[test]
    fn rejects_base64_characters_whitespace_and_padding_with_stable_errors() {
        let base = encode(&template(32)).unwrap();
        for replacement in ["!", " "] {
            let mut bad = base.clone();
            if let ParameterValue::String(text) = field_mut(&mut bad, 5) {
                text.replace_range(0..1, replacement);
            }
            assert_eq!(decode(&bad), Err(TemplateCodecError::InvalidBase64));
        }
        let mut missing = base.clone();
        if let ParameterValue::String(text) = field_mut(&mut missing, 5) {
            text.pop();
        }
        assert_eq!(
            decode(&missing),
            Err(TemplateCodecError::PointDataLengthMismatch)
        );
        let mut wrong = base;
        if let ParameterValue::String(text) = field_mut(&mut wrong, 5) {
            let n = text.len();
            text.replace_range(n - 2..n - 1, "=");
        }
        assert_eq!(decode(&wrong), Err(TemplateCodecError::InvalidBase64));
    }

    #[test]
    fn rejects_text_length_count_mismatch_crc_format_and_crc_mismatch() {
        let base = encode(&template(32)).unwrap();
        let mut bad = base.clone();
        *field_mut(&mut bad, 4) = ParameterValue::Int64(33);
        assert_eq!(
            decode(&bad),
            Err(TemplateCodecError::PointDataLengthMismatch)
        );
        let mut bad = base.clone();
        *field_mut(&mut bad, 6) = ParameterValue::String("ABCDEF00".into());
        assert_eq!(decode(&bad), Err(TemplateCodecError::InvalidCrcText));
        let mut bad = base;
        *field_mut(&mut bad, 6) = ParameterValue::String("00000000".into());
        assert_eq!(decode(&bad), Err(TemplateCodecError::IntegrityMismatch));
    }

    #[test]
    fn rejects_unsorted_duplicate_out_of_bounds_and_degenerate_points_after_crc() {
        let base = encode(&template(32)).unwrap();
        let cases = [
            {
                let mut p = points(32);
                p.swap(0, 1);
                p
            },
            {
                let mut p = points(32);
                p[1] = p[0];
                p
            },
            {
                let mut p = points(32);
                p[31].x = 1280;
                p
            },
        ];
        let errors = [
            TemplateError::PointsNotStrictlyOrdered,
            TemplateError::PointsNotStrictlyOrdered,
            TemplateError::PointOutOfBounds,
        ];
        for (points, error) in cases.into_iter().zip(errors) {
            let raw = points
                .iter()
                .flat_map(|p| p.x.to_le_bytes().into_iter().chain(p.y.to_le_bytes()))
                .collect::<Vec<_>>();
            let mut bad = base.clone();
            set_raw(&mut bad, &raw, 32, false);
            assert_eq!(decode(&bad), Err(TemplateCodecError::IntegrityMismatch));
            let mut bad = base.clone();
            set_raw(&mut bad, &raw, 32, true);
            assert_eq!(
                decode(&bad),
                Err(TemplateCodecError::InvalidTemplate(error))
            );
        }
        for count in [0, 31] {
            let p = points(count);
            let raw = p
                .iter()
                .flat_map(|p| p.x.to_le_bytes().into_iter().chain(p.y.to_le_bytes()))
                .collect::<Vec<_>>();
            let mut bad = base.clone();
            set_raw(&mut bad, &raw, count, false);
            assert_eq!(decode(&bad), Err(TemplateCodecError::IntegrityMismatch));
            let mut bad = base.clone();
            set_raw(&mut bad, &raw, count, true);
            assert_eq!(
                decode(&bad),
                Err(TemplateCodecError::InvalidTemplate(
                    TemplateError::TooFewEdgePoints
                ))
            );
        }
    }

    #[test]
    fn oversized_and_malformed_declarations_fail_before_allocation() {
        let base = encode(&template(32)).unwrap();
        let mut bad = base.clone();
        *field_mut(&mut bad, 4) = ParameterValue::Int64(-1);
        assert_eq!(decode(&bad), Err(TemplateCodecError::InvalidElementCount));
        let mut bad = base.clone();
        *field_mut(&mut bad, 4) = ParameterValue::Int64(8193);
        *field_mut(&mut bad, 5) = ParameterValue::String("A".repeat(MAX_POINT_DATA_BASE64_LEN + 1));
        assert_eq!(decode(&bad), Err(TemplateCodecError::ElementCountExceeded));
        let mut bad = base.clone();
        *field_mut(&mut bad, 5) = ParameterValue::String("A".repeat(MAX_POINT_DATA_BASE64_LEN + 1));
        assert_eq!(decode(&bad), Err(TemplateCodecError::Base64TextTooLong));
        let mut bad = base;
        *field_mut(&mut bad, 1) = ParameterValue::Int64(1281);
        assert_eq!(decode(&bad), Err(TemplateCodecError::InvalidDimension));
    }
}
