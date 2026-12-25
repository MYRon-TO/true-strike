//! Pure candidate generation and status classification for stage-output references.

use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    domain::id::{ChannelId, DecisionFieldId, OperatorId, StageId},
    gui::expression::{CandidateTypeConstraintError, ExpressionNodeForm, StageOutputRefForm},
    scheme::{ExpressionType, OperatorEditorCatalog, OperatorEditorEntry},
};

/// A typed choice for a decision-expression stage-output reference.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceCandidate {
    pub channel_id: ChannelId,
    pub channel_display_name: String,
    pub stage_id: StageId,
    pub stage_display_name: String,
    pub operator_id: OperatorId,
    pub field_id: DecisionFieldId,
    pub value_type: ExpressionType,
}

impl ReferenceCandidate {
    /// Returns a label that remains unambiguous when stages share a display name.
    #[must_use]
    pub fn display_label(&self) -> String {
        format!("{} ({})", self.stage_display_name, self.stage_id.as_str())
    }
}

/// Resolve even disabled or type-incompatible stages from the unfiltered draft.
pub(super) fn reference_channel<'a>(
    snapshot: &'a DraftConfigSnapshot,
    reference: &'a StageOutputRefForm,
) -> Option<&'a ChannelId> {
    let Some(stage_id) = &reference.stage_id else {
        return reference.pending_channel_id.as_ref();
    };
    snapshot
        .channels
        .iter()
        .find(|channel| {
            channel
                .stages
                .iter()
                .any(|stage| &stage.stage_id == stage_id)
        })
        .map(|channel| &channel.channel_id)
}

/// Filtering preserves draft order, so each channel and stage forms one contiguous slice.
pub(super) fn channel_groups(
    candidates: &[ReferenceCandidate],
) -> impl Iterator<Item = &[ReferenceCandidate]> {
    candidates.chunk_by(|a, b| a.channel_id == b.channel_id)
}

pub(super) fn stage_groups(
    channel: &[ReferenceCandidate],
) -> impl Iterator<Item = &[ReferenceCandidate]> {
    channel.chunk_by(|a, b| a.stage_id == b.stage_id)
}

/// Finds a candidate by its typed IDs without consulting its display label.
#[must_use]
pub fn reference_candidate_for_ids<'a>(
    candidates: &'a [ReferenceCandidate],
    stage_id: &StageId,
    field_id: &DecisionFieldId,
) -> Option<&'a ReferenceCandidate> {
    candidates
        .iter()
        .find(|candidate| &candidate.stage_id == stage_id && &candidate.field_id == field_id)
}

#[cfg(test)]
/// Reasons why a candidate query can legitimately have no choices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceCandidateEmptyReason {
    NoEnabledStage,
    NoDecisionField,
    NoCompatibleField,
}

/// Failure or empty-result reason while creating reference candidates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceCandidateError {
    MissingOperator {
        stage_id: StageId,
        operator_id: OperatorId,
    },
    CatalogInconsistent {
        stage_id: StageId,
        operator_id: OperatorId,
    },
    NoEnabledStage,
    NoDecisionField,
    NoCompatibleField,
    InvalidExpressionPath,
    ExpressionTypeConflict {
        value_type: ExpressionType,
    },
}

#[cfg(test)]
impl ReferenceCandidateError {
    #[must_use]
    pub fn empty_reason(&self) -> Option<ReferenceCandidateEmptyReason> {
        match self {
            Self::NoEnabledStage => Some(ReferenceCandidateEmptyReason::NoEnabledStage),
            Self::NoDecisionField => Some(ReferenceCandidateEmptyReason::NoDecisionField),
            Self::NoCompatibleField => Some(ReferenceCandidateEmptyReason::NoCompatibleField),
            Self::MissingOperator { .. }
            | Self::CatalogInconsistent { .. }
            | Self::InvalidExpressionPath
            | Self::ExpressionTypeConflict { .. } => None,
        }
    }
}

/// The state of a typed reference in the current draft and editor catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceStatus {
    StageUnselected {
        field_id: Option<DecisionFieldId>,
    },
    FieldUnselected {
        stage_id: StageId,
    },
    Valid {
        candidate: ReferenceCandidate,
    },
    TypeMismatch {
        candidate: ReferenceCandidate,
    },
    StageMissing {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
    StageDisabled {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
    FieldMissing {
        stage_id: StageId,
        field_id: DecisionFieldId,
    },
    CatalogInconsistent {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
}

/// Generates choices in draft stage order and catalog field declaration order.
///
/// This function only reads the snapshot and immutable editor catalog. In particular, it does
/// not run configuration validation, build an inspection plan, or inspect stage output values.
#[must_use = "use the generated candidates or explicit error"]
#[cfg(test)]
pub fn reference_candidates(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    generate_reference_candidates(snapshot, catalog)
}

/// See [`reference_candidates`].
#[must_use = "use the generated candidates or explicit error"]
pub fn generate_reference_candidates(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    let mut candidates = Vec::new();
    let mut enabled_stage_count = 0;
    let mut enabled_stage_has_field = false;

    for channel in &snapshot.channels {
        for stage in &channel.stages {
            if !stage.enabled {
                continue;
            }
            enabled_stage_count += 1;

            let Some(entry) = catalog.entry(&stage.operator_id) else {
                return Err(ReferenceCandidateError::MissingOperator {
                    stage_id: stage.stage_id.clone(),
                    operator_id: stage.operator_id.clone(),
                });
            };
            if !catalog_is_consistent(catalog) || !catalog_entry_is_consistent(entry) {
                return Err(ReferenceCandidateError::CatalogInconsistent {
                    stage_id: stage.stage_id.clone(),
                    operator_id: stage.operator_id.clone(),
                });
            }

            if !entry.decision_fields.is_empty() {
                enabled_stage_has_field = true;
            }
            candidates.extend(
                entry
                    .decision_fields
                    .iter()
                    .map(|field| ReferenceCandidate {
                        channel_id: channel.channel_id.clone(),
                        channel_display_name: channel.display_name.clone(),
                        stage_id: stage.stage_id.clone(),
                        stage_display_name: stage.display_name.clone(),
                        operator_id: stage.operator_id.clone(),
                        field_id: field.field_id.clone(),
                        value_type: field.value_type,
                    }),
            );
        }
    }
    if enabled_stage_count == 0 {
        return Err(ReferenceCandidateError::NoEnabledStage);
    }
    if !enabled_stage_has_field {
        return Err(ReferenceCandidateError::NoDecisionField);
    }
    Ok(candidates)
}

/// Filters candidates for one selected expression node while preserving candidate order.
///
/// This only uses local expression structure and the currently available candidates. It does
/// not run complete decision-rule or configuration validation.
#[must_use = "use the filtered candidates or explicit error"]
pub fn filter_reference_candidates(
    expression: &ExpressionNodeForm,
    selected_path: &[usize],
    candidates: &[ReferenceCandidate],
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    let constraint = expression
        .candidate_type_constraint(selected_path, |stage_id, field_id| {
            candidates
                .iter()
                .find(|candidate| {
                    candidate.stage_id == *stage_id && candidate.field_id == *field_id
                })
                .map(|candidate| candidate.value_type)
        })
        .map_err(|error| match error {
            CandidateTypeConstraintError::InvalidPath => {
                ReferenceCandidateError::InvalidExpressionPath
            }
            CandidateTypeConstraintError::OrderingRequiresNumeric(value_type) => {
                ReferenceCandidateError::ExpressionTypeConflict { value_type }
            }
        })?;

    let filtered: Vec<_> = candidates
        .iter()
        .filter(|candidate| constraint.accepts(candidate.value_type))
        .cloned()
        .collect();
    if filtered.is_empty() {
        return Err(ReferenceCandidateError::NoCompatibleField);
    }
    Ok(filtered)
}

/// Generates and then filters candidates for the selected expression path.
#[must_use = "use the filtered candidates or explicit error"]
pub fn reference_candidates_for_expression(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
    expression: &ExpressionNodeForm,
    selected_path: &[usize],
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    let candidates = generate_reference_candidates(snapshot, catalog)?;
    filter_reference_candidates(expression, selected_path, &candidates)
}

/// Include the owning node's constraints without treating missing siblings as typed.
pub(super) fn reference_status_at(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
    root: &ExpressionNodeForm,
    path: &[usize],
    reference: &super::expression::StageOutputRefForm,
) -> ReferenceStatus {
    let status = reference_status(
        snapshot,
        catalog,
        reference.stage_id.as_ref(),
        reference.field_id.as_ref(),
    );
    let ReferenceStatus::Valid { candidate } = status else {
        return status;
    };
    let constraint = root.candidate_type_constraint(path, |stage, field| {
        match reference_status(snapshot, catalog, Some(stage), Some(field)) {
            ReferenceStatus::Valid { candidate } => Some(candidate.value_type),
            _ => None,
        }
    });
    if constraint.is_ok_and(|constraint| constraint.accepts(candidate.value_type)) {
        ReferenceStatus::Valid { candidate }
    } else {
        ReferenceStatus::TypeMismatch { candidate }
    }
}

pub(super) fn has_invalid_reference(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
    root: &ExpressionNodeForm,
) -> bool {
    fn visit(
        snapshot: &DraftConfigSnapshot,
        catalog: &OperatorEditorCatalog,
        root: &ExpressionNodeForm,
        node: &ExpressionNodeForm,
        path: &mut Vec<usize>,
    ) -> bool {
        if let ExpressionNodeForm::StageOutputRef { reference } = node {
            return !matches!(
                reference_status_at(snapshot, catalog, root, path, reference),
                ReferenceStatus::Valid { .. }
            );
        }
        node.children().enumerate().any(|(index, child)| {
            path.push(index);
            let invalid = visit(snapshot, catalog, root, child, path);
            path.pop();
            invalid
        })
    }
    visit(snapshot, catalog, root, root, &mut Vec::new())
}

/// Classifies a form's optional typed IDs without repairing or selecting either ID.
#[must_use]
pub fn reference_status(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
    stage_id: Option<&StageId>,
    field_id: Option<&DecisionFieldId>,
) -> ReferenceStatus {
    let Some(stage_id) = stage_id else {
        return ReferenceStatus::StageUnselected {
            field_id: field_id.cloned(),
        };
    };

    let Some((channel, stage)) = snapshot.channels.iter().find_map(|channel| {
        channel
            .stages
            .iter()
            .find(|stage| &stage.stage_id == stage_id)
            .map(|stage| (channel, stage))
    }) else {
        return ReferenceStatus::StageMissing {
            stage_id: stage_id.clone(),
            field_id: field_id.cloned(),
        };
    };
    if !stage.enabled {
        return ReferenceStatus::StageDisabled {
            stage_id: stage_id.clone(),
            field_id: field_id.cloned(),
        };
    }
    let Some(field_id) = field_id else {
        return ReferenceStatus::FieldUnselected {
            stage_id: stage_id.clone(),
        };
    };

    let Some(entry) = catalog.entry(&stage.operator_id) else {
        return ReferenceStatus::CatalogInconsistent {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    };
    if !catalog_is_consistent(catalog) || !catalog_entry_is_consistent(entry) {
        return ReferenceStatus::CatalogInconsistent {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    }

    let Some(decision_field) = entry
        .decision_fields
        .iter()
        .find(|candidate| &candidate.field_id == field_id)
    else {
        return ReferenceStatus::FieldMissing {
            stage_id: stage_id.clone(),
            field_id: field_id.clone(),
        };
    };

    ReferenceStatus::Valid {
        candidate: ReferenceCandidate {
            channel_id: channel.channel_id.clone(),
            channel_display_name: channel.display_name.clone(),
            stage_id: stage_id.clone(),
            stage_display_name: stage.display_name.clone(),
            operator_id: stage.operator_id.clone(),
            field_id: decision_field.field_id.clone(),
            value_type: decision_field.value_type,
        },
    }
}

fn catalog_is_consistent(catalog: &OperatorEditorCatalog) -> bool {
    catalog.entries().enumerate().all(|(index, entry)| {
        catalog_entry_is_consistent(entry)
            && !catalog
                .entries()
                .take(index)
                .any(|previous| previous.operator_id == entry.operator_id)
    })
}

fn catalog_entry_is_consistent(entry: &OperatorEditorEntry) -> bool {
    entry.operator_id.is_valid()
        && !entry.display_name.is_empty()
        && entry.display_name.chars().count() <= 128
        && !entry.display_name.chars().any(char::is_control)
        && entry
            .decision_fields
            .iter()
            .all(|field| field.field_id.is_valid())
        && entry
            .decision_fields
            .iter()
            .enumerate()
            .all(|(index, field)| {
                !entry.decision_fields[..index]
                    .iter()
                    .any(|previous| previous.field_id == field.field_id)
            })
}

#[cfg(test)]
#[path = "reference_candidates_tests.rs"]
mod tests;
