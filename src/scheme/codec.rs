//! Strict, in-memory JSON decoding for v1 scheme configurations.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};

use crate::domain::id::{DecisionFieldId, OperatorId, SchemeId, StageId};

use super::error::ConfigLoadPhase;
use super::model::{
    ComparisonOperator, DecisionRule, Expression, ExpressionValue, FiniteF64,
    InspectionSchemeConfig, ParameterValue, StageConfig,
};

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
    AlwaysPass,
    AlwaysFail,
    Expression { expression: ExpressionWire },
}

impl DecisionRuleWire {
    fn materialize(self) -> Result<DecisionRule, ConfigDecodeError> {
        Ok(match self {
            Self::AlwaysPass => DecisionRule::AlwaysPass,
            Self::AlwaysFail => DecisionRule::AlwaysFail,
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
