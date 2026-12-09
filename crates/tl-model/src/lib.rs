//! Thermal IR v1: strict input model, validation and revision hashing.

pub mod advice;
pub mod ir;
pub mod result;
pub mod validate;

pub use advice::{AdviceReport, AdviceSummary, Finding, Severity};
pub use ir::*;
pub use result::*;
pub use validate::{validate, Issue, ValidationReport};

pub const IR_SCHEMA: &str = "thermal-ir/v1";
pub const RESULT_SCHEMA: &str = "thermal-ir/result/v1";
pub const ADVICE_SCHEMA: &str = "thermal-ir/advice/v1";
