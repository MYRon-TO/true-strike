//! Scheme configuration, built-in descriptors, immutable plans, and inspection runtime.

use true_strike_domain as domain;
use true_strike_domain::execution_contracts;
use true_strike_vision as shape;

#[cfg(test)]
fn inspection_cancellation_grace_period_fixture() -> std::time::Duration {
    std::time::Duration::from_secs(10)
}

mod builtin_operators;
mod inspection;
mod inspection_plan;
mod scheme_config;

#[cfg(feature = "qualification-support")]
pub mod diagnostics;

/// Declarative inspection configuration and codec boundary.
pub mod config {
    pub use crate::scheme_config::*;

    pub mod codec {
        pub use crate::scheme_config::codec::*;
    }
    pub mod descriptor {
        pub use crate::scheme_config::descriptor::*;
    }
    pub mod error {
        pub use crate::scheme_config::error::*;
    }
    pub mod expression {
        pub use crate::scheme_config::expression::*;
    }
    pub mod model {
        pub use crate::scheme_config::model::*;
    }
    pub mod mutation {
        pub use crate::scheme_config::mutation::*;
    }
    pub mod validation {
        pub use crate::scheme_config::validation::*;
    }
}

/// Read-only operator descriptors and the composition-time registry boundary.
pub mod descriptor {
    pub use crate::builtin_operators::registry::*;
}

/// Built-in authoring and presentation contracts needed by outer composition layers.
pub mod operators {
    pub mod color_mean_match {
        pub use crate::builtin_operators::color_mean_match::*;
    }
    pub mod color_measurement {
        pub use crate::builtin_operators::color_measurement::*;
    }
    pub mod shape_template_match {
        pub use crate::builtin_operators::shape_template_match::*;

        /// Bounded authoring facade for application and composition adapters.
        pub mod authoring_shape {
            pub use crate::builtin_operators::shape_template_match::authoring::{
                AuthoringError, AuthoringValues, build_new_parameters, edit_parameters,
                parse_authoring_parameters, replace_extracted_template,
            };

            pub mod matching {
                pub use true_strike_vision::matching::MatchParameters;
            }

            pub mod preprocess {
                pub use true_strike_vision::preprocess::{
                    EdgeThresholds, ExtractionError, ExtractionOutcome, ShapeExtraction,
                    ShapeTemplateBounds, extract_shape_template, validate_extraction_inputs,
                };
            }

            pub mod template {
                pub use true_strike_vision::template::{EdgePoint, ShapeTemplate, TemplateError};
            }
        }
    }
}

/// Immutable inspection plans and plan construction.
pub mod plan {
    pub use crate::inspection_plan::*;
}

/// Inspection execution ports, messages, outcomes, and presentation data.
pub mod runtime {
    pub use crate::inspection::*;
}
