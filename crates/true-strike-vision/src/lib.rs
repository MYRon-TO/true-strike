//! Production shape-template codecs and vision algorithms.

pub mod codec;
#[cfg(feature = "qualification-support")]
pub mod diagnostics;
pub mod distance;
pub mod matching;
pub mod netpbm;
pub mod preprocess;
pub mod template;

use true_strike_domain as domain;
use true_strike_domain::execution_contracts;
