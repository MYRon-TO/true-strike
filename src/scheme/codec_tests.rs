mod decode_tests {
    use super::super::*;

    fn minimal(extra: &str) -> String {
        format!(
            r#"{{"format_version":2,"scheme_id":" Invalid ","revision":0,"name":"","stages":[],"decision_rule":{{"kind":"always_pass"}}{extra}}}"#
        )
    }

    struct EmptyRegistry;
    impl OperatorConfigRegistry for EmptyRegistry {
        fn get(
            &self,
            _: &OperatorId,
        ) -> Option<&super::super::super::registry::OperatorConfigDescriptor> {
            None
        }
    }

    #[test]
    fn encode_rejects_config_that_fails_full_validation() {
        let config = decode(minimal("").as_bytes()).unwrap();
        assert!(encode(&config, &EmptyRegistry).is_err());
    }

    #[test]
    fn decode_leaves_domain_validation_for_later() {
        let config = decode(minimal("").as_bytes()).unwrap();
        assert_eq!(config.scheme_id.as_str(), " Invalid ");
        assert_eq!(config.revision, 0);
    }

    #[test]
    fn rejects_bom_syntax_unknown_and_duplicate_fields() {
        assert!(decode(b"\xef\xbb\xbf{}").is_err());
        assert!(decode(b"{/*x*/}").is_err());
        assert!(decode(minimal(",\"unknown\":1").as_bytes()).is_err());
        assert!(decode(br#"{"format_version":2,"format_version":2,"scheme_id":"a","revision":1,"name":"a","stages":[],"decision_rule":{"kind":"always_pass"}}"#).is_err());
    }

    #[test]
    fn numeric_categories_and_ranges_are_strict() {
        assert!(
            decode(
                minimal("")
                    .replace("\"revision\":0", "\"revision\":0.0")
                    .as_bytes()
            )
            .is_err()
        );
        let bad_literal = minimal("").replace("{\"kind\":\"always_pass\"}", "{\"kind\":\"expression\",\"expression\":{\"kind\":\"literal\",\"type\":\"float64\",\"value\":1}}");
        assert!(decode(bad_literal.as_bytes()).is_err());
    }
}

mod encode_tests {
    use super::super::*;

    struct EmptyRegistry;

    impl OperatorConfigRegistry for EmptyRegistry {
        fn get(
            &self,
            _: &OperatorId,
        ) -> Option<&super::super::super::registry::OperatorConfigDescriptor> {
            None
        }
    }

    #[test]
    fn encode_rejects_invalid_config_before_producing_bytes() {
        let config = decode(br#"{"format_version":2,"scheme_id":"a","revision":0,"name":"a","stages":[],"decision_rule":{"kind":"always_pass"}}"#).unwrap();
        assert!(encode(&config, &EmptyRegistry).is_err());
    }
}
