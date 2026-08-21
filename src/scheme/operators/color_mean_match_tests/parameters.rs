    use super::*;
    use crate::scheme::registry::validate_parameters;

    fn f(value: f64) -> ParameterValue {
        ParameterValue::Float64(crate::scheme::FiniteF64::new(value).unwrap())
    }
    fn valid() -> ParameterValue {
        ParameterValue::Object(vec![
            (
                "roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), f(0.0)),
                    ("y".into(), f(0.0)),
                    ("width".into(), f(1.0)),
                    ("height".into(), f(1.0)),
                ]),
            ),
            (
                "target".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(0.0)),
                    ("s".into(), f(0.0)),
                    ("v".into(), f(1.0)),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(180.0)),
                    ("s".into(), f(1.0)),
                    ("v".into(), f(1.0)),
                ]),
            ),
        ])
    }
    fn validate(value: &ParameterValue) -> Result<(), ParameterValidationError> {
        validate_parameters(&operator_id(), &parameter_contract(), value)
    }
    fn set(value: &mut ParameterValue, group: &str, name: &str, replacement: ParameterValue) {
        let ParameterValue::Object(root) = value else {
            unreachable!()
        };
        let ParameterValue::Object(group_values) =
            &mut root.iter_mut().find(|(key, _)| key == group).unwrap().1
        else {
            unreachable!()
        };
        group_values
            .iter_mut()
            .find(|(key, _)| key == name)
            .unwrap()
            .1 = replacement;
    }
    fn assert_error(value: &ParameterValue, suffix: &str, path: &[&str]) {
        let error = validate(value).unwrap_err();
        assert_eq!(error.code, format!("{ERROR_PREFIX}{suffix}"));
        let expected: Vec<_> = path
            .iter()
            .map(|name| ParameterPathSegment::Field(ParameterFieldId::new(*name).unwrap()))
            .collect();
        assert_eq!(error.path.segments, expected);
    }

    #[test]
    fn stable_range_and_relation_errors_have_exact_paths() {
        for (group, name, replacement, suffix, path) in [
            (
                "roi",
                "x",
                f(1.0),
                "roi_origin_out_of_range",
                vec!["roi", "x"],
            ),
            (
                "roi",
                "y",
                f(-0.1),
                "roi_origin_out_of_range",
                vec!["roi", "y"],
            ),
            (
                "roi",
                "width",
                f(0.0),
                "roi_size_out_of_range",
                vec!["roi", "width"],
            ),
            (
                "roi",
                "height",
                f(1.1),
                "roi_size_out_of_range",
                vec!["roi", "height"],
            ),
            ("roi", "x", f(0.5), "roi_out_of_bounds", vec!["roi"]),
            (
                "target",
                "h_deg",
                f(360.0),
                "target_h_out_of_range",
                vec!["target", "h_deg"],
            ),
            (
                "target",
                "s",
                f(-0.1),
                "target_sv_out_of_range",
                vec!["target", "s"],
            ),
            (
                "target",
                "v",
                f(1.1),
                "target_sv_out_of_range",
                vec!["target", "v"],
            ),
            (
                "tolerance",
                "h_deg",
                f(180.1),
                "tolerance_h_out_of_range",
                vec!["tolerance", "h_deg"],
            ),
            (
                "tolerance",
                "s",
                f(-0.1),
                "tolerance_sv_out_of_range",
                vec!["tolerance", "s"],
            ),
            (
                "tolerance",
                "v",
                f(1.1),
                "tolerance_sv_out_of_range",
                vec!["tolerance", "v"],
            ),
        ] {
            let mut value = valid();
            set(&mut value, group, name, replacement);
            assert_error(&value, suffix, &path);
        }
    }

    #[test]
    fn structural_errors_and_first_error_follow_declaration_order() {
        let mut value = valid();
        let ParameterValue::Object(root) = &mut value else {
            unreachable!()
        };
        let ParameterValue::Object(roi) = &mut root[0].1 else {
            unreachable!()
        };
        roi.remove(0);
        roi.push(("extra".into(), f(0.0)));
        assert_error(&value, "missing_field", &["roi", "x"]);
        let mut value = valid();
        set(&mut value, "roi", "x", ParameterValue::Int64(0));
        assert_error(&value, "invalid_type", &["roi", "x"]);
        let mut value = valid();
        let ParameterValue::Object(root) = &mut value else {
            unreachable!()
        };
        root.push(("extra".into(), f(0.0)));
        assert_error(&value, "unknown_field", &[]);

        let mut value = valid();
        set(&mut value, "roi", "x", f(-0.1));
        set(&mut value, "roi", "width", f(0.0));
        assert_error(&value, "roi_origin_out_of_range", &["roi", "x"]);
    }

    #[test]
    fn boundaries_build_an_immutable_typed_executable() {
        let value = valid();
        validate(&value).unwrap();
        let parsed = parse_validated(&value);
        assert_eq!(parsed.roi.width, 1.0);
        let executable = ColorMeanMatchExecutable { parameters: parsed };
        assert_eq!(executable.parameters().tolerance.h_deg, 180.0);
        let descriptor = descriptor();
        assert_eq!(
            descriptor.input_contract.frame_access,
            FrameAccess::Required
        );
        assert_eq!(descriptor.output_contract.decision_fields.len(), 7);
        assert_eq!(descriptor.output_contract.measurements.len(), 10);
        assert!(descriptor.output_contract.defects.is_empty());
        assert!(descriptor.output_contract.visualization.is_empty());
        assert_eq!(descriptor.parameter_error_codes.len(), 12);
        assert!(
            descriptor
                .parameter_error_codes
                .iter()
                .any(|error| { error.code == "operator.color_mean_match.parameter.non_finite" })
        );

        let mut upper_bound = valid();
        set(&mut upper_bound, "roi", "x", f(0.5));
        set(&mut upper_bound, "roi", "width", f(0.5));
        set(&mut upper_bound, "target", "h_deg", f(359.999_999));
        set(&mut upper_bound, "target", "s", f(1.0));
        set(&mut upper_bound, "target", "v", f(0.0));
        set(&mut upper_bound, "tolerance", "h_deg", f(0.0));
        set(&mut upper_bound, "tolerance", "s", f(0.0));
        set(&mut upper_bound, "tolerance", "v", f(0.0));
        validate(&upper_bound).unwrap();
    }

    #[test]
    fn positive_size_lost_in_float_addition_is_rejected() {
        let mut value = valid();
        set(&mut value, "roi", "x", f(0.9999999999999999));
        set(&mut value, "roi", "width", f(f64::MIN_POSITIVE));
        assert_error(&value, "roi_unrepresentable", &["roi"]);
    }

    #[test]
    fn finite_value_boundary_rejects_non_finite_before_operator_validation() {
        assert!(crate::scheme::FiniteF64::new(f64::NAN).is_none());
        assert!(crate::scheme::FiniteF64::new(f64::INFINITY).is_none());
        assert!(crate::scheme::FiniteF64::new(f64::NEG_INFINITY).is_none());

        let descriptor = descriptor();
        assert!(
            descriptor
                .parameter_error_codes
                .iter()
                .any(|error| { error.code == "operator.color_mean_match.parameter.non_finite" })
        );
        // ParameterValue::Float64 contains FiniteF64, so the declared operator
        // error is intentionally unreachable after this upstream type boundary.
        assert!(matches!(f(0.0), ParameterValue::Float64(_)));
    }
