//! Structured configuration locations and application command errors.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigLoadPhase {
    Open,
    Read,
    Decode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigSavePhase {
    Serialize,
    WriteTemporaryFile,
    ReplaceOriginal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigLocation {
    Root,
    SchemeId,
    Revision,
    Name,
    Channels,
    Channel {
        index: u64,
        field: ChannelLocation,
    },
    Stage {
        channel_index: u64,
        index: u64,
        location: StageLocation,
    },
    DecisionRule(DecisionRuleLocation),
}

impl ConfigLocation {
    pub fn channel(index: usize, field: ChannelLocation) -> Option<Self> {
        Some(Self::Channel {
            index: index.try_into().ok()?,
            field,
        })
    }
    pub fn stage(channel_index: usize, index: usize, location: StageLocation) -> Option<Self> {
        Some(Self::Stage {
            channel_index: channel_index.try_into().ok()?,
            index: index.try_into().ok()?,
            location,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChannelLocation {
    Self_,
    ChannelId,
    DisplayName,
    Stages,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StageLocation {
    Self_,
    StageId,
    DisplayName,
    OperatorId,
    Enabled,
    Parameters(ParameterPath),
}

pub use crate::execution_contracts::{ParameterPath, ParameterPathSegment};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecisionRuleLocation {
    Self_,
    Kind,
    Expression(ExpressionPath),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpressionPath {
    pub segments: Vec<ExpressionPathSegment>,
}

impl ExpressionPath {
    pub fn root() -> Self {
        Self::default()
    }

    pub fn with(mut self, segment: ExpressionPathSegment) -> Self {
        self.segments.push(segment);
        self
    }

    pub fn with_operand_at(self, index: usize) -> Option<Self> {
        Some(self.with(ExpressionPathSegment::OperandAt(u64::try_from(index).ok()?)))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpressionPathSegment {
    Operand,
    OperandAt(u64),
    Left,
    Right,
    Operator,
    LiteralType,
    LiteralValue,
    ReferenceStageId,
    ReferenceFieldId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressionErrorCode {
    ExpressionTooDeep,
    ExpressionTooLarge,
    InvalidLiteral,
    InvalidArity,
    InvalidOperandType,
    InvalidExpression,
    ReferenceStageNotFound,
    ReferenceStageDisabled,
    ReferenceFieldNotFound,
    ReferenceTypeMismatch,
    RootTypeMismatch,
}

impl ExpressionErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExpressionTooDeep => "decision_rule.expression_too_deep",
            Self::ExpressionTooLarge => "decision_rule.expression_too_large",
            Self::InvalidLiteral => "decision_rule.invalid_literal",
            Self::InvalidArity => "decision_rule.invalid_arity",
            Self::InvalidOperandType => "decision_rule.invalid_operand_type",
            Self::InvalidExpression => "decision_rule.invalid_expression",
            Self::ReferenceStageNotFound => "decision_rule.reference_stage_not_found",
            Self::ReferenceStageDisabled => "decision_rule.reference_stage_disabled",
            Self::ReferenceFieldNotFound => "decision_rule.reference_field_not_found",
            Self::ReferenceTypeMismatch => "decision_rule.reference_type_mismatch",
            Self::RootTypeMismatch => "decision_rule.root_type_mismatch",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpressionCheckError {
    pub path: ExpressionPath,
    pub code: ExpressionErrorCode,
    pub diagnostic: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppCommandError {
    ConfigLoadFailed {
        config_path: PathBuf,
        phase: ConfigLoadPhase,
        diagnostic: String,
    },
    ConfigInvalid {
        location: ConfigLocation,
        code: String,
        diagnostic: String,
    },
    ConfigSaveFailed {
        config_path: PathBuf,
        phase: ConfigSavePhase,
        diagnostic: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::ParameterFieldId;

    #[test]
    fn paths_compose_as_closed_structural_segments() {
        let parameter = ParameterPath::root()
            .with(ParameterPathSegment::Field(
                ParameterFieldId::new("roi").unwrap(),
            ))
            .with_index(3)
            .unwrap()
            .with(ParameterPathSegment::ReferenceFieldId);
        assert_eq!(parameter.segments.len(), 3);
        assert_eq!(parameter.segments[1], ParameterPathSegment::Index(3));

        let expression = ExpressionPath::root()
            .with(ExpressionPathSegment::Left)
            .with_operand_at(2)
            .unwrap()
            .with(ExpressionPathSegment::LiteralValue);
        assert_eq!(expression.segments[1], ExpressionPathSegment::OperandAt(2));
        assert_eq!(
            ConfigLocation::stage(2, 4, StageLocation::Parameters(parameter)),
            Some(ConfigLocation::Stage {
                channel_index: 2,
                index: 4,
                location: StageLocation::Parameters(ParameterPath {
                    segments: vec![
                        ParameterPathSegment::Field(ParameterFieldId::new("roi").unwrap()),
                        ParameterPathSegment::Index(3),
                        ParameterPathSegment::ReferenceFieldId,
                    ],
                }),
            })
        );
    }

    #[test]
    fn errors_keep_stable_fields_separate_from_diagnostics() {
        let error = AppCommandError::ConfigInvalid {
            location: ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(
                ExpressionPath::root().with(ExpressionPathSegment::Operator),
            )),
            code: "decision_rule.invalid_expression".into(),
            diagnostic: "operator is not valid here".into(),
        };
        let AppCommandError::ConfigInvalid {
            location,
            code,
            diagnostic,
        } = error
        else {
            panic!("config invalid expected");
        };
        assert_eq!(code, "decision_rule.invalid_expression");
        assert_eq!(diagnostic, "operator is not valid here");
        assert!(matches!(location, ConfigLocation::DecisionRule(_)));
    }

    #[test]
    fn load_and_save_errors_preserve_path_and_phase() {
        let load = AppCommandError::ConfigLoadFailed {
            config_path: PathBuf::from("scheme.json"),
            phase: ConfigLoadPhase::Decode,
            diagnostic: "duplicate field".into(),
        };
        assert!(matches!(
            load,
            AppCommandError::ConfigLoadFailed {
                phase: ConfigLoadPhase::Decode,
                ..
            }
        ));

        let save = AppCommandError::ConfigSaveFailed {
            config_path: PathBuf::from("scheme.json"),
            phase: ConfigSavePhase::Serialize,
            diagnostic: "invalid configuration".into(),
        };
        assert!(matches!(
            save,
            AppCommandError::ConfigSaveFailed {
                phase: ConfigSavePhase::Serialize,
                ..
            }
        ));
    }
}
