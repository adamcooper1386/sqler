//! Custom error types for sqler
//!
//! This module defines typed errors that map to distinct exit codes
//! for CD/deployment reliability.

use thiserror::Error;

/// Exit codes for different error categories
pub mod exit_codes {
    pub const SUCCESS: i32 = 0;
    pub const EXECUTION: i32 = 1;
    pub const CONNECTION: i32 = 2;
    pub const LOCK_CONTENTION: i32 = 3;
    pub const MODIFIED_MIGRATION: i32 = 4;
    pub const MIGRATION_DRIFT: i32 = 4;
    pub const TIMEOUT: i32 = 5;
}

/// Sqler error types with distinct exit codes
#[derive(Error, Debug)]
pub enum SqlerError {
    /// SQL execution error (syntax, constraint violation, etc.)
    #[error("{message}")]
    Execution {
        message: String,
        #[source]
        source: Option<anyhow::Error>,
    },

    /// Database connection error (network, auth, etc.)
    #[error("{message}")]
    Connection {
        message: String,
        #[source]
        source: Option<anyhow::Error>,
    },

    /// Lock contention (another migration is running)
    #[error("{message}")]
    LockContention { message: String },

    /// Modified migration detected (file changed after being applied)
    #[error("{message}")]
    ModifiedMigration { message: String, filename: String },

    /// Migration files and the tracking ledger do not match
    #[error("{message}")]
    MigrationDrift { message: String },

    /// Operation timeout exceeded
    #[error("{message}")]
    Timeout { message: String },
}

impl SqlerError {
    /// Get the exit code for this error type
    pub fn exit_code(&self) -> i32 {
        match self {
            SqlerError::Execution { .. } => exit_codes::EXECUTION,
            SqlerError::Connection { .. } => exit_codes::CONNECTION,
            SqlerError::LockContention { .. } => exit_codes::LOCK_CONTENTION,
            SqlerError::ModifiedMigration { .. } => exit_codes::MODIFIED_MIGRATION,
            SqlerError::MigrationDrift { .. } => exit_codes::MIGRATION_DRIFT,
            SqlerError::Timeout { .. } => exit_codes::TIMEOUT,
        }
    }

    /// Get the category name for this error (used in JSON output)
    pub fn category(&self) -> &'static str {
        match self {
            SqlerError::Execution { .. } => "execution",
            SqlerError::Connection { .. } => "connection",
            SqlerError::LockContention { .. } => "lock_contention",
            SqlerError::ModifiedMigration { .. } => "modified_migration",
            SqlerError::MigrationDrift { .. } => "migration_drift",
            SqlerError::Timeout { .. } => "timeout",
        }
    }

    /// Create an execution error from a message
    pub fn execution(message: impl Into<String>) -> Self {
        SqlerError::Execution {
            message: message.into(),
            source: None,
        }
    }

    /// Create an execution error with a source
    pub fn execution_with_source(message: impl Into<String>, source: anyhow::Error) -> Self {
        SqlerError::Execution {
            message: message.into(),
            source: Some(source),
        }
    }

    /// Create a connection error from a message
    pub fn connection(message: impl Into<String>) -> Self {
        SqlerError::Connection {
            message: message.into(),
            source: None,
        }
    }

    /// Create a connection error with a source
    pub fn connection_with_source(message: impl Into<String>, source: anyhow::Error) -> Self {
        SqlerError::Connection {
            message: message.into(),
            source: Some(source),
        }
    }

    /// Create a lock contention error
    pub fn lock_contention(message: impl Into<String>) -> Self {
        SqlerError::LockContention {
            message: message.into(),
        }
    }

    /// Create a modified migration error
    pub fn modified_migration(filename: impl Into<String>, message: impl Into<String>) -> Self {
        SqlerError::ModifiedMigration {
            message: message.into(),
            filename: filename.into(),
        }
    }

    /// Create a migration drift error
    pub fn migration_drift(message: impl Into<String>) -> Self {
        SqlerError::MigrationDrift {
            message: message.into(),
        }
    }

    /// Create a timeout error
    pub fn timeout(message: impl Into<String>) -> Self {
        SqlerError::Timeout {
            message: message.into(),
        }
    }
}

/// Convert sqlx errors to SqlerError
impl From<sqlx::Error> for SqlerError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::Io(_)
            | sqlx::Error::Tls(_)
            | sqlx::Error::PoolTimedOut
            | sqlx::Error::PoolClosed
            | sqlx::Error::WorkerCrashed => SqlerError::Connection {
                message: e.to_string(),
                source: Some(e.into()),
            },
            sqlx::Error::Configuration(_) => SqlerError::Execution {
                message: e.to_string(),
                source: Some(e.into()),
            },
            _ => SqlerError::Execution {
                message: e.to_string(),
                source: Some(e.into()),
            },
        }
    }
}

/// Convert anyhow errors to SqlerError (defaults to execution error)
impl From<anyhow::Error> for SqlerError {
    fn from(e: anyhow::Error) -> Self {
        SqlerError::Execution {
            message: e.to_string(),
            source: Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exit_codes() {
        assert_eq!(SqlerError::execution("test").exit_code(), 1);
        assert_eq!(SqlerError::connection("test").exit_code(), 2);
        assert_eq!(SqlerError::lock_contention("test").exit_code(), 3);
        assert_eq!(
            SqlerError::modified_migration("file.sql", "test").exit_code(),
            4
        );
        assert_eq!(SqlerError::migration_drift("test").exit_code(), 4);
        assert_eq!(SqlerError::timeout("test").exit_code(), 5);
    }

    #[test]
    fn test_categories() {
        assert_eq!(SqlerError::execution("test").category(), "execution");
        assert_eq!(SqlerError::connection("test").category(), "connection");
        assert_eq!(
            SqlerError::lock_contention("test").category(),
            "lock_contention"
        );
        assert_eq!(
            SqlerError::modified_migration("file.sql", "test").category(),
            "modified_migration"
        );
        assert_eq!(
            SqlerError::migration_drift("test").category(),
            "migration_drift"
        );
        assert_eq!(SqlerError::timeout("test").category(), "timeout");
    }

    #[test]
    fn test_error_display() {
        let err = SqlerError::execution("SQL syntax error");
        assert_eq!(err.to_string(), "SQL syntax error");

        let err = SqlerError::connection("Connection refused");
        assert_eq!(err.to_string(), "Connection refused");
    }

    #[test]
    fn test_sqlx_error_conversion() {
        // Pool timeout should map to connection error
        let sqlx_err = sqlx::Error::PoolTimedOut;
        let sqler_err: SqlerError = sqlx_err.into();
        assert_eq!(sqler_err.exit_code(), exit_codes::CONNECTION);
    }
}
