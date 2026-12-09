//! Shared primitives: typed errors, unit conversion, stable hashing.
#![forbid(unsafe_code)]

pub mod hash;
pub mod units;

use std::fmt;

/// Machine-readable error codes shared by the CLI, engine and wasm ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidInput,
    RevisionConflict,
    NumericalFailure,
    Io,
    Unsupported,
    Internal,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "E_INVALID_INPUT",
            Self::RevisionConflict => "E_REVISION_CONFLICT",
            Self::NumericalFailure => "E_NUMERICAL_FAILURE",
            Self::Io => "E_IO",
            Self::Unsupported => "E_UNSUPPORTED",
            Self::Internal => "E_INTERNAL",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlError {
    pub code: ErrorCode,
    pub message: String,
}

impl TlError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::RevisionConflict, message)
    }

    pub fn numerical(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NumericalFailure, message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Io, message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unsupported, message)
    }
}

impl fmt::Display for TlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for TlError {}

pub type Result<T> = std::result::Result<T, TlError>;

pub const KERNEL_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(ErrorCode::InvalidInput.as_str(), "E_INVALID_INPUT");
        assert_eq!(ErrorCode::RevisionConflict.as_str(), "E_REVISION_CONFLICT");
    }
}
