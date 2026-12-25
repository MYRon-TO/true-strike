//! Deterministic, toolkit-independent tolerance percentage mapping.

pub const DEFAULT_TOLERANCE_PERCENT: u8 = 50;
pub const TOLERANCE_INPUT_ERROR: &str = "请输入 0 到 100 的整数";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TolerancePercentInput {
    pub text: String,
    pub error: Option<&'static str>,
}

impl TolerancePercentInput {
    pub fn mapped(percent: u8) -> Self {
        Self {
            text: percent.to_string(),
            error: None,
        }
    }

    pub fn custom() -> Self {
        Self {
            text: String::new(),
            error: None,
        }
    }

    pub fn parse(&mut self, text: String) -> Option<u8> {
        self.text = text;
        let percent = (!self.text.is_empty()
            && self.text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| self.text.parse::<u8>().ok())
        .flatten()
        .filter(|percent| *percent <= 100);
        self.error = percent.is_none().then_some(TOLERANCE_INPUT_ERROR);
        percent
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToleranceEditMode {
    Simplified,
    Detailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TolerancePercentState {
    Mapped(u8),
    Custom,
}

impl TolerancePercentState {
    pub(super) fn summary(self, input: &TolerancePercentInput) -> String {
        if input.error.is_some() {
            return "输入无效".into();
        }
        match self {
            Self::Mapped(percent) => format!("{percent}%"),
            Self::Custom => "自定义".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorTolerance {
    pub h_deg: f64,
    pub s: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeTolerance {
    pub maximum_match_distance: f64,
    pub minimum_edge_coverage: f64,
    pub maximum_missing_ratio: f64,
}

pub fn color_tolerance_from_percent(percent: u8) -> Option<ColorTolerance> {
    let p = percent_to_fraction(percent)?;
    Some(ColorTolerance {
        h_deg: 30.0 * p,
        s: 0.20 * p,
        v: 0.20 * p,
    })
}

pub fn color_tolerance_percent(fields: ColorTolerance) -> Option<u8> {
    (0..=100).find(|&percent| color_tolerance_from_percent(percent) == Some(fields))
}

pub fn shape_tolerance_from_percent(percent: u8) -> Option<ShapeTolerance> {
    let p = percent_to_fraction(percent)?;
    Some(ShapeTolerance {
        maximum_match_distance: 6.0 * p,
        minimum_edge_coverage: 1.0 - 0.46 * p,
        maximum_missing_ratio: 0.46 * p,
    })
}

pub fn shape_tolerance_percent(fields: ShapeTolerance) -> Option<u8> {
    (0..=100).find(|&percent| shape_tolerance_from_percent(percent) == Some(fields))
}

fn percent_to_fraction(percent: u8) -> Option<f64> {
    (percent <= 100).then(|| f64::from(percent) / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerance_fixed_vectors_are_exact() {
        assert_eq!(
            color_tolerance_from_percent(0),
            Some(ColorTolerance {
                h_deg: 0.0,
                s: 0.0,
                v: 0.0
            })
        );
        assert_eq!(
            color_tolerance_from_percent(50),
            Some(ColorTolerance {
                h_deg: 15.0,
                s: 0.1,
                v: 0.1
            })
        );
        assert_eq!(
            color_tolerance_from_percent(100),
            Some(ColorTolerance {
                h_deg: 30.0,
                s: 0.2,
                v: 0.2
            })
        );
        assert_eq!(
            shape_tolerance_from_percent(0),
            Some(ShapeTolerance {
                maximum_match_distance: 0.0,
                minimum_edge_coverage: 1.0,
                maximum_missing_ratio: 0.0
            })
        );
        assert_eq!(
            shape_tolerance_from_percent(50),
            Some(ShapeTolerance {
                maximum_match_distance: 3.0,
                minimum_edge_coverage: 0.77,
                maximum_missing_ratio: 0.23
            })
        );
        assert_eq!(
            shape_tolerance_from_percent(100),
            Some(ShapeTolerance {
                maximum_match_distance: 6.0,
                minimum_edge_coverage: 0.54,
                maximum_missing_ratio: 0.46
            })
        );
        assert_eq!(color_tolerance_from_percent(101), None);
        assert_eq!(shape_tolerance_from_percent(101), None);
    }

    #[test]
    fn tolerance_all_101_integer_percentages_round_trip() {
        for percent in 0..=100 {
            let color = color_tolerance_from_percent(percent).unwrap();
            assert_eq!(color_tolerance_percent(color), Some(percent));
            let shape = shape_tolerance_from_percent(percent).unwrap();
            assert_eq!(shape_tolerance_percent(shape), Some(percent));
        }
    }

    #[test]
    fn tolerance_adjacent_percentages_are_monotonically_more_permissive() {
        for percent in 0..100 {
            let color = color_tolerance_from_percent(percent).unwrap();
            let next_color = color_tolerance_from_percent(percent + 1).unwrap();
            assert!(
                next_color.h_deg > color.h_deg && next_color.s > color.s && next_color.v > color.v
            );
            let shape = shape_tolerance_from_percent(percent).unwrap();
            let next_shape = shape_tolerance_from_percent(percent + 1).unwrap();
            assert!(next_shape.maximum_match_distance > shape.maximum_match_distance);
            assert!(next_shape.minimum_edge_coverage < shape.minimum_edge_coverage);
            assert!(next_shape.maximum_missing_ratio > shape.maximum_missing_ratio);
        }
    }

    #[test]
    fn tolerance_each_individually_deviated_field_is_custom() {
        let color = color_tolerance_from_percent(50).unwrap();
        for changed in [
            ColorTolerance {
                h_deg: color.h_deg + 0.001,
                ..color
            },
            ColorTolerance {
                s: color.s + 0.001,
                ..color
            },
            ColorTolerance {
                v: color.v + 0.001,
                ..color
            },
        ] {
            assert_eq!(color_tolerance_percent(changed), None);
        }
        let shape = shape_tolerance_from_percent(50).unwrap();
        for changed in [
            ShapeTolerance {
                maximum_match_distance: shape.maximum_match_distance + 0.001,
                ..shape
            },
            ShapeTolerance {
                minimum_edge_coverage: shape.minimum_edge_coverage + 0.001,
                ..shape
            },
            ShapeTolerance {
                maximum_missing_ratio: shape.maximum_missing_ratio + 0.001,
                ..shape
            },
        ] {
            assert_eq!(shape_tolerance_percent(changed), None);
        }
    }
}
