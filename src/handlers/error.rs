use std::fmt::{self, Display};

use poise::serenity_prelude::Error as SerenityError;
use thiserror::Error;

/// Where the error came from, used to decide how to report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorOrigin {
    /// Caused by the user (bad input, missing permission, ...).
    User,
    /// Caused by our own code.
    Internal,
    /// Caused by something we depend on (Discord, database, ...).
    External,
    /// We don't know.
    Unknown,
}

impl Display for ErrorOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::User => write!(f, "user"),
            Self::Internal => write!(f, "internal"),
            Self::External => write!(f, "external"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// What kind of error happened, mirroring the old TypeScript `ErrorKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErrorKind {
    #[error("already exists")]
    AlreadyExists,
    #[error("blocked action")]
    BlockedAction,
    #[error("canceled action")]
    CanceledAction,
    #[error("corrupted file")]
    CorruptedFile,
    #[error("empty value")]
    EmptyValue,
    #[error("ghost editing")]
    GhostEditing,
    #[error("invalid value")]
    InvalidValue,
    #[error("logic error")]
    LogicError,
    #[error("missing parameter")]
    MissingParam,
    #[error("missing variable")]
    MissingVariable,
    #[error("not enough arguments")]
    NotEnoughArgs,
    #[error("not found")]
    NotFound,
    #[error("not sent")]
    NotSent,
    #[error("nullish value")]
    NullishValue,
    #[error("syntax error")]
    SyntaxError,
    #[error("timeout")]
    TimeOut,
    #[error("type error")]
    TypeError,
    #[error("other")]
    Other,
}

/// The single error type used across the bot.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct BotError {
    pub message: String,
    pub kind: ErrorKind,
    pub origin: ErrorOrigin,
    #[source]
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl BotError {
    /// Build an error with an explicit origin.
    pub fn new(message: impl Into<String>, kind: ErrorKind, origin: ErrorOrigin) -> Self {
        Self {
            message: message.into(),
            kind,
            origin,
            source: None,
        }
    }

    /// A user-facing error. The message is expected to be localized already.
    pub fn user(message: impl Into<String>, kind: ErrorKind) -> Self {
        Self::new(message, kind, ErrorOrigin::User)
    }

    /// An error caused by our own code.
    pub fn internal(message: impl Into<String>, kind: ErrorKind) -> Self {
        Self::new(message, kind, ErrorOrigin::Internal)
    }

    /// Attach the underlying error for logging.
    pub fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.source = Some(Box::new(source));
        self
    }

    /// Whether the error should be shown to the user as-is.
    pub fn is_user_error(&self) -> bool {
        matches!(self.origin, ErrorOrigin::User)
    }
}

impl From<SerenityError> for BotError {
    fn from(value: SerenityError) -> Self {
        Self::new(value.to_string(), ErrorKind::Other, ErrorOrigin::External).with_source(value)
    }
}

impl From<sqlx::Error> for BotError {
    fn from(value: sqlx::Error) -> Self {
        Self::new(value.to_string(), ErrorKind::Other, ErrorOrigin::External).with_source(value)
    }
}

impl From<std::io::Error> for BotError {
    fn from(value: std::io::Error) -> Self {
        Self::new(
            value.to_string(),
            ErrorKind::CorruptedFile,
            ErrorOrigin::Internal,
        )
        .with_source(value)
    }
}

/// Alias used everywhere in the bot, and as poise's error type.
pub type BotErr = BotError;
