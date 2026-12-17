mod decode_tests {
    use super::super::*;

    fn minimal(extra: &str) -> String {
        format!(
            r#"{{"format_version":3,"scheme_id":" Invalid ","revision":0,"name":"","channels":[{{"channel_id":"main","display_name":"Main","stages":[]}}],"decision_rule":{{"kind":"always_pass"}}{extra}}}"#
        )
    }

    struct EmptyRegistry;
    impl OperatorConfigRegistry for EmptyRegistry {
        fn get(&self, _: &OperatorId) -> Option<&crate::descriptor::OperatorConfigDescriptor> {
            None
        }

        fn descriptors(
            &self,
        ) -> Box<dyn Iterator<Item = &crate::descriptor::OperatorConfigDescriptor> + '_> {
            Box::new(std::iter::empty())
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
        assert!(decode(br#"{"format_version":3,"format_version":3,"scheme_id":"a","revision":1,"name":"a","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#).is_err());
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
        fn get(&self, _: &OperatorId) -> Option<&crate::descriptor::OperatorConfigDescriptor> {
            None
        }

        fn descriptors(
            &self,
        ) -> Box<dyn Iterator<Item = &crate::descriptor::OperatorConfigDescriptor> + '_> {
            Box::new(std::iter::empty())
        }
    }

    #[test]
    fn encode_rejects_invalid_config_before_producing_bytes() {
        let config = decode(br#"{"format_version":3,"scheme_id":"a","revision":0,"name":"a","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#).unwrap();
        assert!(encode(&config, &EmptyRegistry).is_err());
    }

    #[test]
    fn shape_template_uses_v3_json_schema_field_order() {
        use crate::descriptor::{ParameterField, ParameterSchema};
        use crate::domain::id::ParameterFieldId;
        use crate::shape::{
            codec as shape_codec,
            template::{EdgePoint, ShapeTemplate},
        };

        let names = [
            "template_format_version",
            "canonical_width",
            "canonical_height",
            "coordinate_system",
            "element_count",
            "point_data_base64",
            "integrity_crc32",
        ];
        let fields = names
            .iter()
            .map(|name| ParameterField {
                field_id: ParameterFieldId::new(*name).unwrap(),
                required: true,
                schema: if matches!(
                    *name,
                    "coordinate_system" | "point_data_base64" | "integrity_crc32"
                ) {
                    ParameterSchema::String {
                        min_length: 0,
                        max_length: shape_codec::MAX_TEMPLATE_PARAMETER_ENCODED_LEN,
                    }
                } else {
                    ParameterSchema::Int64 {
                        minimum: None,
                        maximum: None,
                    }
                },
            })
            .collect();
        let schema = ParameterSchema::Object { fields };
        let points = (0..32).map(|x| EdgePoint { x, y: 0 }).collect();
        let value = crate::operators::shape_template_match::encode_template_parameter(
            &ShapeTemplate::new(32, 1, points).unwrap(),
        )
        .unwrap();
        let mut json = String::new();
        parameter(&mut json, &value, &schema, 0);
        let positions = names.map(|name| json.find(&format!("\"{name}\"")).unwrap());
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["template_format_version"], 1);
    }
}
