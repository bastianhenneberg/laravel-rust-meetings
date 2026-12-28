//! How a change answers when it isn't allowed, isn't possible now, or its input doesn't pass.

use std::fmt;

use laravel::errors::Status;
use laravel::lang;
use laravel::validation::InvalidInput;

use crate::messages::{RECORDING_RUNS, RECORDING_RUNS_BY};

/// A change that someone may not make, such as ending a meeting they don't host: it answers `403 Forbidden` with its
/// message in the current language.
#[derive(Clone, Debug, PartialEq, Eq, Status)]
#[status(403)]
#[non_exhaustive]
pub struct Refused {
    /// Why, as the English text of one of the package's messages, the key of its translation.
    pub message: &'static str,
    translated: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.translated)
    }
}

impl std::error::Error for Refused {}

/// A change that the meeting's state doesn't allow now: it answers `409 Conflict` with its message in the current
/// language.
///
/// Such as joining a meeting that has ended, or a guest asking to join before a host let them in.
#[derive(Clone, Debug, PartialEq, Eq, Status)]
#[status(409)]
#[non_exhaustive]
pub struct NotNow {
    /// Why, as the English text of one of the package's messages, the key of its translation.
    pub message: &'static str,
    translated: String,
}

impl fmt::Display for NotNow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.translated)
    }
}

impl std::error::Error for NotNow {}

/// The refusal with `message`, in the current language.
pub(crate) fn refused(message: &'static str) -> laravel::Error {
    Refused {
        message,
        translated: lang::get!(message),
    }
    .into()
}

/// The answer that the meeting's state doesn't allow it now, with `message` in the current language.
pub(crate) fn not_now(message: &'static str) -> laravel::Error {
    NotNow {
        message,
        translated: lang::get!(message),
    }
    .into()
}

/// The answer that the meeting is recorded already, which `starter` started; without a name, such as after their account
/// is gone, only that it is.
pub(crate) fn already_recorded(starter: &str) -> laravel::Error {
    if starter.is_empty() {
        return not_now(RECORDING_RUNS);
    }
    NotNow {
        message: RECORDING_RUNS_BY,
        translated: lang::get!(RECORDING_RUNS_BY, name = starter),
    }
    .into()
}

/// The validation error (`422`) with `message` under `field`, in the current language.
pub(crate) fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, lang::get!(message));
    errors.into()
}
