//! Strict, in-memory JSON decoding for v1 scheme configurations.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};

use crate::domain::id::{DecisionFieldId, OperatorId, SchemeId, StageId};

use super::error::AppCommandError;
use super::error::ConfigLoadPhase;
use super::model::{
    ComparisonOperator, DecisionRule, Expression, ExpressionValue, FiniteF64,
    InspectionSchemeConfig, ParameterValue, StageConfig,
};
use super::registry::{OperatorConfigRegistry, ParameterSchema};
use super::validation::validate_config;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigDecodeError {
    diagnostic: String,
}

impl ConfigDecodeError {
    pub const fn phase(&self) -> ConfigLoadPhase {
        ConfigLoadPhase::Decode
    }

    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }
}

impl fmt::Display for ConfigDecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.diagnostic)
    }
}

impl std::error::Error for ConfigDecodeError {}

/// Decodes one complete v1 configuration without performing file I/O or domain validation.
pub fn decode(bytes: &[u8]) -> Result<InspectionSchemeConfig, ConfigDecodeError> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(error("UTF-8 BOM is not permitted"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|cause| error(format!("invalid UTF-8: {cause}")))?;
    let wire: ConfigFile = serde_json::from_str(text)
        .map_err(|cause| error(format!("invalid v1 configuration JSON: {cause}")))?;
    if wire.format_version.as_str() != "1" {
        return Err(error("format_version must be the JSON integer 1"));
    }
    Ok(InspectionSchemeConfig {
        scheme_id: SchemeId::from_unchecked_lexeme(wire.scheme_id),
        revision: parse_u64_integer(&wire.revision, "revision")?,
        name: wire.name,
        stages: wire
            .stages
            .into_iter()
            .map(StageWire::materialize)
            .collect(),
        decision_rule: wire.decision_rule.materialize()?,
    })
}

/// Validates and deterministically encodes one complete v1 configuration in memory.
pub fn encode(
    config: &InspectionSchemeConfig,
    registry: &impl OperatorConfigRegistry,
) -> Result<Vec<u8>, AppCommandError> {
    validate_config(config, registry)?;
    let mut out = String::from("{\n  \"format_version\": 1,\n  \"scheme_id\": ");
    string(&mut out, config.scheme_id.as_str());
    out.push_str(",\n  \"revision\": ");
    out.push_str(&config.revision.to_string());
    out.push_str(",\n  \"name\": ");
    string(&mut out, &config.name);
    out.push_str(",\n  \"stages\": [");
    for (i, stage) in config.stages.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    {\n      \"stage_id\": ");
        string(&mut out, stage.stage_id.as_str());
        out.push_str(",\n      \"operator_id\": ");
        string(&mut out, stage.operator_id.as_str());
        out.push_str(if stage.enabled {
            ",\n      \"enabled\": true,\n      \"parameters\": "
        } else {
            ",\n      \"enabled\": false,\n      \"parameters\": "
        });
        let schema = &registry
            .get(&stage.operator_id)
            .expect("validated operator")
            .parameter_contract
            .schema;
        parameter(&mut out, &stage.parameters, schema, 3);
        out.push_str("\n    }");
    }
    if config.stages.is_empty() {
        out.push_str("],\n  \"decision_rule\": ");
    } else {
        out.push_str("\n  ],\n  \"decision_rule\": ");
    }
    rule(&mut out, &config.decision_rule, 1);
    out.push_str("\n}\n");
    Ok(out.into_bytes())
}

fn string(out: &mut String, value: &str) {
    out.push_str(&serde_json::to_string(value).expect("string"));
}
fn nl(out: &mut String, indent: usize) {
    out.push('\n');
    out.push_str(&"  ".repeat(indent));
}

fn parameter(out: &mut String, value: &ParameterValue, schema: &ParameterSchema, indent: usize) {
    match (value, schema) {
        (ParameterValue::Null, _) => out.push_str("null"),
        (ParameterValue::Bool(v), _) => out.push_str(if *v { "true" } else { "false" }),
        (ParameterValue::Int64(v), _) => out.push_str(&v.to_string()),
        (ParameterValue::Float64(v), _) => {
            out.push_str(&serde_json::to_string(&v.get()).expect("finite"))
        }
        (ParameterValue::String(v), _) => string(out, v),
        (ParameterValue::Array(values), ParameterSchema::Array { item_schema, .. }) => {
            out.push('[');
            for (i, value) in values.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, indent + 1);
                parameter(out, value, item_schema, indent + 1);
            }
            if !values.is_empty() {
                nl(out, indent);
            }
            out.push(']');
        }
        (ParameterValue::Object(values), ParameterSchema::Object { fields }) => {
            out.push('{');
            let mut count = 0;
            for field in fields {
                if let Some((_, value)) = values
                    .iter()
                    .find(|(name, _)| name == field.field_id.as_str())
                {
                    if count > 0 {
                        out.push(',');
                    }
                    nl(out, indent + 1);
                    string(out, field.field_id.as_str());
                    out.push_str(": ");
                    parameter(out, value, &field.schema, indent + 1);
                    count += 1;
                }
            }
            if count > 0 {
                nl(out, indent);
            }
            out.push('}');
        }
        (ParameterValue::Object(values), ParameterSchema::StageOutputReference { .. }) => {
            out.push('{');
            for (i, name) in ["stage_id", "field_id"].iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, indent + 1);
                string(out, name);
                out.push_str(": ");
                let (_, value) = values
                    .iter()
                    .find(|(key, _)| key == name)
                    .expect("validated reference");
                parameter(out, value, schema, indent + 1);
            }
            nl(out, indent);
            out.push('}');
        }
        _ => unreachable!("configuration was fully validated"),
    }
}

fn rule(out: &mut String, value: &DecisionRule, indent: usize) {
    match value {
        DecisionRule::AlwaysPass => out.push_str("{\n    \"kind\": \"always_pass\"\n  }"),
        DecisionRule::AlwaysFail => out.push_str("{\n    \"kind\": \"always_fail\"\n  }"),
        DecisionRule::Expression(value) => {
            out.push_str("{\n    \"kind\": \"expression\",\n    \"expression\": ");
            expression(out, value, indent + 1);
            out.push_str("\n  }");
        }
    }
}

fn expression(out: &mut String, value: &Expression, indent: usize) {
    out.push('{');
    nl(out, indent + 1);
    match value {
        Expression::Literal(v) => {
            out.push_str("\"kind\": \"literal\",");
            nl(out, indent + 1);
            let kind = match v {
                ExpressionValue::Bool(_) => "bool",
                ExpressionValue::Int64(_) => "int64",
                ExpressionValue::Float64(_) => "float64",
                ExpressionValue::String(_) => "string",
            };
            out.push_str("\"type\": ");
            string(out, kind);
            out.push(',');
            nl(out, indent + 1);
            out.push_str("\"value\": ");
            match v {
                ExpressionValue::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
                ExpressionValue::Int64(v) => out.push_str(&v.to_string()),
                ExpressionValue::Float64(v) => {
                    out.push_str(&serde_json::to_string(&v.get()).unwrap())
                }
                ExpressionValue::String(v) => string(out, v),
            }
        }
        Expression::StageOutputRef { stage_id, field_id } => {
            out.push_str("\"kind\": \"stage_output_ref\",");
            nl(out, indent + 1);
            out.push_str("\"stage_id\": ");
            string(out, stage_id.as_str());
            out.push(',');
            nl(out, indent + 1);
            out.push_str("\"field_id\": ");
            string(out, field_id.as_str());
        }
        Expression::Not(v) => {
            out.push_str("\"kind\": \"not\",");
            nl(out, indent + 1);
            out.push_str("\"operand\": ");
            expression(out, v, indent + 1);
        }
        Expression::And(values) | Expression::Or(values) => {
            out.push_str(if matches!(value, Expression::And(_)) {
                "\"kind\": \"and\","
            } else {
                "\"kind\": \"or\","
            });
            nl(out, indent + 1);
            out.push_str("\"operands\": [");
            for (i, v) in values.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, indent + 2);
                expression(out, v, indent + 2);
            }
            if !values.is_empty() {
                nl(out, indent + 1);
            }
            out.push(']');
        }
        Expression::Compare {
            operator,
            left,
            right,
        } => {
            out.push_str("\"kind\": \"compare\",");
            nl(out, indent + 1);
            out.push_str("\"operator\": ");
            string(
                out,
                match operator {
                    ComparisonOperator::Eq => "eq",
                    ComparisonOperator::Ne => "ne",
                    ComparisonOperator::Lt => "lt",
                    ComparisonOperator::Le => "le",
                    ComparisonOperator::Gt => "gt",
                    ComparisonOperator::Ge => "ge",
                },
            );
            out.push(',');
            nl(out, indent + 1);
            out.push_str("\"left\": ");
            expression(out, left, indent + 1);
            out.push(',');
            nl(out, indent + 1);
            out.push_str("\"right\": ");
            expression(out, right, indent + 1);
        }
    }
    nl(out, indent);
    out.push('}');
}

fn error(message: impl Into<String>) -> ConfigDecodeError {
    ConfigDecodeError {
        diagnostic: message.into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    format_version: serde_json::Number,
    scheme_id: String,
    revision: serde_json::Number,
    name: String,
    stages: Vec<StageWire>,
    decision_rule: DecisionRuleWire,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageWire {
    stage_id: String,
    operator_id: String,
    enabled: bool,
    parameters: Parameter,
}

impl StageWire {
    fn materialize(self) -> StageConfig {
        StageConfig {
            stage_id: StageId::from_unchecked_lexeme(self.stage_id),
            operator_id: OperatorId::from_unchecked_lexeme(self.operator_id),
            enabled: self.enabled,
            parameters: self.parameters.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum DecisionRuleWire {
    AlwaysPass {},
    AlwaysFail {},
    Expression { expression: ExpressionWire },
}

impl DecisionRuleWire {
    fn materialize(self) -> Result<DecisionRule, ConfigDecodeError> {
        Ok(match self {
            Self::AlwaysPass {} => DecisionRule::AlwaysPass,
            Self::AlwaysFail {} => DecisionRule::AlwaysFail,
            Self::Expression { expression } => DecisionRule::Expression(expression.materialize()?),
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ExpressionWire {
    Literal {
        #[serde(rename = "type")]
        value_type: LiteralType,
        value: Parameter,
    },
    StageOutputRef {
        stage_id: String,
        field_id: String,
    },
    Not {
        operand: Box<ExpressionWire>,
    },
    And {
        operands: Vec<ExpressionWire>,
    },
    Or {
        operands: Vec<ExpressionWire>,
    },
    Compare {
        operator: OperatorWire,
        left: Box<ExpressionWire>,
        right: Box<ExpressionWire>,
    },
}

impl ExpressionWire {
    fn materialize(self) -> Result<Expression, ConfigDecodeError> {
        Ok(match self {
            Self::Literal { value_type, value } => {
                Expression::Literal(value_type.materialize(value.0)?)
            }
            Self::StageOutputRef { stage_id, field_id } => Expression::StageOutputRef {
                stage_id: StageId::from_unchecked_lexeme(stage_id),
                field_id: DecisionFieldId::from_unchecked_lexeme(field_id),
            },
            Self::Not { operand } => Expression::Not(Box::new(operand.materialize()?)),
            Self::And { operands } => Expression::And(materialize_many(operands)?),
            Self::Or { operands } => Expression::Or(materialize_many(operands)?),
            Self::Compare {
                operator,
                left,
                right,
            } => Expression::Compare {
                operator: operator.into(),
                left: Box::new(left.materialize()?),
                right: Box::new(right.materialize()?),
            },
        })
    }
}

fn materialize_many(values: Vec<ExpressionWire>) -> Result<Vec<Expression>, ConfigDecodeError> {
    values
        .into_iter()
        .map(ExpressionWire::materialize)
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum LiteralType {
    Bool,
    Int64,
    Float64,
    String,
}

impl LiteralType {
    fn materialize(self, value: ParameterValue) -> Result<ExpressionValue, ConfigDecodeError> {
        match (self, value) {
            (Self::Bool, ParameterValue::Bool(value)) => Ok(ExpressionValue::Bool(value)),
            (Self::Int64, ParameterValue::Int64(value)) => Ok(ExpressionValue::Int64(value)),
            (Self::Float64, ParameterValue::Float64(value)) => Ok(ExpressionValue::Float64(value)),
            (Self::String, ParameterValue::String(value)) => Ok(ExpressionValue::String(value)),
            _ => Err(error("literal value does not match its explicit type")),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum OperatorWire {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl From<OperatorWire> for ComparisonOperator {
    fn from(value: OperatorWire) -> Self {
        match value {
            OperatorWire::Eq => Self::Eq,
            OperatorWire::Ne => Self::Ne,
            OperatorWire::Lt => Self::Lt,
            OperatorWire::Le => Self::Le,
            OperatorWire::Gt => Self::Gt,
            OperatorWire::Ge => Self::Ge,
        }
    }
}

struct Parameter(ParameterValue);

impl<'de> Deserialize<'de> for Parameter {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ParameterVisitor).map(Self)
    }
}

struct ParameterVisitor;
impl<'de> Visitor<'de> for ParameterVisitor {
    type Value = ParameterValue;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(ParameterValue::Null)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
        Ok(ParameterValue::Bool(v))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(ParameterValue::String(v.into()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
        Ok(ParameterValue::String(v))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
        Ok(ParameterValue::Int64(v))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
        i64::try_from(v)
            .map(ParameterValue::Int64)
            .map_err(|_| E::custom("integer is outside i64 range"))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        FiniteF64::new(v)
            .map(ParameterValue::Float64)
            .ok_or_else(|| E::custom("floating number is not finite"))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element::<Parameter>()? {
            values.push(value.0);
        }
        Ok(ParameterValue::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let Some(first_key) = map.next_key::<String>()? else {
            return Ok(ParameterValue::Object(Vec::new()));
        };
        if first_key == "$serde_json::private::Number" {
            let lexeme = map.next_value::<String>()?;
            return parameter_number(&lexeme).map_err(de::Error::custom);
        }
        let mut seen = HashSet::from([first_key.clone()]);
        let mut fields = vec![(first_key, map.next_value::<Parameter>()?.0)];
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(de::Error::custom(format!("duplicate field `{key}`")));
            }
            fields.push((key, map.next_value::<Parameter>()?.0));
        }
        Ok(ParameterValue::Object(fields))
    }
}

fn parse_u64_integer(number: &serde_json::Number, field: &str) -> Result<u64, ConfigDecodeError> {
    let lexeme = number.as_str();
    if lexeme.contains(['.', 'e', 'E']) {
        return Err(error(format!("{field} must use integer JSON syntax")));
    }
    lexeme
        .parse()
        .map_err(|_| error(format!("{field} is outside u64 range")))
}

fn parameter_number(lexeme: &str) -> Result<ParameterValue, String> {
    if lexeme.contains(['.', 'e', 'E']) {
        let value: f64 = lexeme
            .parse()
            .map_err(|_| "floating number is outside f64 range")?;
        return FiniteF64::new(value)
            .map(ParameterValue::Float64)
            .ok_or_else(|| "floating number is not finite".into());
    }
    lexeme
        .parse::<i64>()
        .map(ParameterValue::Int64)
        .map_err(|_| "integer is outside i64 range".into())
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    fn minimal(extra: &str) -> String {
        format!(
            r#"{{"format_version":1,"scheme_id":" Invalid ","revision":0,"name":"","stages":[],"decision_rule":{{"kind":"always_pass"}}{extra}}}"#
        )
    }

    struct EmptyRegistry;
    impl OperatorConfigRegistry for EmptyRegistry {
        fn get(&self, _: &OperatorId) -> Option<&super::super::registry::OperatorConfigDescriptor> {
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
        assert!(decode(br#"{"format_version":1,"format_version":1,"scheme_id":"a","revision":1,"name":"a","stages":[],"decision_rule":{"kind":"always_pass"}}"#).is_err());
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

#[cfg(test)]
mod encode_tests {
    use super::*;

    struct EmptyRegistry;
    impl OperatorConfigRegistry for EmptyRegistry {
        fn get(&self, _: &OperatorId) -> Option<&super::super::registry::OperatorConfigDescriptor> {
            None
        }
    }

    #[test]
    fn encode_rejects_invalid_config_before_producing_bytes() {
        let config = decode(br#"{"format_version":1,"scheme_id":"a","revision":0,"name":"a","stages":[],"decision_rule":{"kind":"always_pass"}}"#).unwrap();
        assert!(encode(&config, &EmptyRegistry).is_err());
    }
}
