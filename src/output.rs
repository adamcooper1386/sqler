//! JSON output types for CI/CD integration
//!
//! This module provides structured output types that can be serialized
//! to JSON for machine-readable output in CI/CD pipelines.

use serde::Serialize;

use crate::error::SqlerError;

/// Top-level JSON output structure
#[derive(Debug, Serialize)]
pub struct JsonOutput {
    /// Overall status of the operation
    pub status: Status,

    /// Migration information (for migrate command)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub migrations: Option<Vec<MigrationInfo>>,

    /// Error information (when status is error)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,

    /// Timing information
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<TimingInfo>,

    /// Summary counts
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<SummaryInfo>,
}

/// Operation status
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Error,
}

/// Information about a single migration
#[derive(Debug, Serialize, Clone)]
pub struct MigrationInfo {
    /// Migration filename (relative path)
    pub filename: String,

    /// Current state of the migration
    pub state: MigrationState,

    /// SHA-256 checksum of the file
    pub checksum: String,

    /// When the migration was applied (if applicable)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<String>,

    /// Whether a rollback file exists
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_rollback: Option<bool>,

    /// Execution time in milliseconds (for applied migrations)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// State of a migration
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MigrationState {
    /// Not yet applied
    Pending,
    /// Applied and checksum matches
    Applied,
    /// Applied but file has changed
    Modified,
    /// Applied migration whose file is absent from disk
    Missing,
    /// Skipped (already applied, no action taken)
    Skipped,
    /// Just applied in this run
    Executed,
    /// Rolled back in this run
    RolledBack,
}

/// Error information for JSON output
#[derive(Debug, Serialize)]
pub struct ErrorInfo {
    /// Exit code that will be used
    pub code: i32,

    /// Error category (execution, connection, etc.)
    pub category: String,

    /// Human-readable error message
    pub message: String,

    /// Additional details (if available)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

impl From<&SqlerError> for ErrorInfo {
    fn from(err: &SqlerError) -> Self {
        ErrorInfo {
            code: err.exit_code(),
            category: err.category().to_string(),
            message: err.to_string(),
            details: match err {
                SqlerError::ModifiedMigration { filename, .. } => {
                    Some(format!("File: {}", filename))
                }
                _ => None,
            },
        }
    }
}

/// Timing information
#[derive(Debug, Serialize)]
pub struct TimingInfo {
    /// Total execution time in milliseconds
    pub total_ms: u64,

    /// Connection time in milliseconds (if measured separately)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_ms: Option<u64>,
}

/// Summary counts for operations
#[derive(Debug, Serialize, Default)]
pub struct SummaryInfo {
    /// Number of migrations applied
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied: Option<usize>,

    /// Number of migrations skipped (already applied)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<usize>,

    /// Number of modified migrations detected
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<usize>,

    /// Number of migrations pending
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<usize>,

    /// Number of ledger migrations missing from disk
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<usize>,

    /// Number of migrations rolled back
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rolled_back: Option<usize>,
}

impl JsonOutput {
    /// Create a success output with no additional data
    pub fn success() -> Self {
        JsonOutput {
            status: Status::Ok,
            migrations: None,
            error: None,
            timing: None,
            summary: None,
        }
    }

    /// Create an error output from a SqlerError
    pub fn from_error(err: &SqlerError) -> Self {
        JsonOutput {
            status: Status::Error,
            migrations: None,
            error: Some(ErrorInfo::from(err)),
            timing: None,
            summary: None,
        }
    }

    /// Set timing information
    pub fn with_timing(mut self, total_ms: u64) -> Self {
        self.timing = Some(TimingInfo {
            total_ms,
            connection_ms: None,
        });
        self
    }

    /// Set migrations list
    pub fn with_migrations(mut self, migrations: Vec<MigrationInfo>) -> Self {
        self.migrations = Some(migrations);
        self
    }

    /// Set summary information
    pub fn with_summary(mut self, summary: SummaryInfo) -> Self {
        self.summary = Some(summary);
        self
    }

    /// Serialize to JSON string
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|e| {
            format!(
                r#"{{"status":"error","error":{{"code":1,"category":"internal","message":"Failed to serialize output: {}"}}}}"#,
                e
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_success_output() {
        let output = JsonOutput::success();
        assert_eq!(output.status, Status::Ok);
        assert!(output.error.is_none());

        let json = output.to_json();
        assert!(json.contains(r#""status": "ok""#));
    }

    #[test]
    fn test_error_output() {
        let err = SqlerError::execution("SQL syntax error near 'SELECT'");
        let output = JsonOutput::from_error(&err);

        assert_eq!(output.status, Status::Error);
        assert!(output.error.is_some());

        let error_info = output.error.as_ref().unwrap();
        assert_eq!(error_info.code, 1);
        assert_eq!(error_info.category, "execution");

        let json = output.to_json();
        assert!(json.contains(r#""status": "error""#));
        assert!(json.contains(r#""code": 1"#));
    }

    #[test]
    fn test_migration_info_serialization() {
        let info = MigrationInfo {
            filename: "01-create-users.sql".to_string(),
            state: MigrationState::Pending,
            checksum: "abc123".to_string(),
            applied_at: None,
            has_rollback: Some(true),
            duration_ms: None,
        };

        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains(r#""filename":"01-create-users.sql""#));
        assert!(json.contains(r#""state":"pending""#));
        assert!(json.contains(r#""has_rollback":true"#));
    }

    #[test]
    fn test_with_timing() {
        let output = JsonOutput::success().with_timing(1234);

        assert!(output.timing.is_some());
        assert_eq!(output.timing.unwrap().total_ms, 1234);
    }

    #[test]
    fn test_summary_skips_none_values() {
        let summary = SummaryInfo {
            applied: Some(3),
            skipped: None,
            modified: Some(1),
            pending: None,
            missing: None,
            rolled_back: None,
        };

        let json = serde_json::to_string(&summary).unwrap();
        assert!(json.contains(r#""applied":3"#));
        assert!(json.contains(r#""modified":1"#));
        assert!(!json.contains("skipped"));
        assert!(!json.contains("pending"));
    }

    #[test]
    fn test_check_output_serializes_missing_and_all_summary_counts() {
        let output = JsonOutput::success()
            .with_migrations(vec![MigrationInfo {
                filename: "deleted.sql".to_string(),
                state: MigrationState::Missing,
                checksum: "ledger-checksum".to_string(),
                applied_at: Some("2026-01-01T00:00:00+00:00".to_string()),
                has_rollback: None,
                duration_ms: None,
            }])
            .with_summary(SummaryInfo {
                applied: Some(0),
                pending: Some(0),
                modified: Some(0),
                missing: Some(1),
                ..SummaryInfo::default()
            });

        let value = serde_json::to_value(output).unwrap();
        assert_eq!(value["migrations"][0]["state"], "missing");
        for key in ["applied", "pending", "modified", "missing"] {
            assert!(value["summary"][key].is_number(), "missing key: {key}");
        }
    }
}
