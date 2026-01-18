//! Migration tracking database operations
//!
//! This module manages the `_sqler_migrations` table for tracking applied migrations,
//! as well as advisory locking for concurrent migration protection.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::types::chrono::{DateTime, Utc};

use crate::connection::Db;
use crate::error::SqlerError;

/// Advisory lock ID for sqler migrations
/// Derived from "sqler_mi" as hex bytes (first 8 bytes)
/// This ensures all sqler instances use the same lock for a given database
pub const SQLER_LOCK_ID: i64 = 0x7371_6c65_725f_6d69;

/// Default lock timeout in seconds
pub const DEFAULT_LOCK_TIMEOUT_SECS: u64 = 30;

/// Represents a tracked migration record from the database
#[derive(Debug, Clone)]
pub struct MigrationRecord {
    pub id: i32,
    pub filename: String,
    pub checksum: String,
    pub applied_at: DateTime<Utc>,
}

/// Status of a migration file relative to tracking table
#[derive(Debug, Clone, PartialEq)]
pub enum MigrationStatus {
    /// Migration has not been applied yet
    Pending,
    /// Migration was applied and checksum matches current file
    Applied,
    /// Migration was applied but file content has changed
    Modified {
        old_checksum: String,
        new_checksum: String,
    },
}

// ============================================================================
// Advisory Locking
// ============================================================================

/// Acquire an advisory lock for migration operations
///
/// Uses PostgreSQL advisory locks to prevent concurrent migrations.
/// The lock is session-scoped and automatically released when the connection closes.
///
/// # Arguments
/// * `db` - Database connection pool
/// * `timeout` - Optional timeout for lock acquisition (default: 30 seconds)
///
/// # Returns
/// * `Ok(())` - Lock acquired successfully
/// * `Err(SqlerError::LockContention)` - Another migration is running
pub async fn acquire_migration_lock(
    db: &Db,
    timeout: Option<Duration>,
) -> Result<(), SqlerError> {
    let timeout = timeout.unwrap_or(Duration::from_secs(DEFAULT_LOCK_TIMEOUT_SECS));
    let start = std::time::Instant::now();
    let poll_interval = Duration::from_millis(100);

    tracing::debug!(
        "Attempting to acquire migration lock (timeout: {}s)",
        timeout.as_secs()
    );

    loop {
        // Try to acquire the lock without blocking
        let result: (bool,) = sqlx::query_as("SELECT pg_try_advisory_lock($1)")
            .bind(SQLER_LOCK_ID)
            .fetch_one(db)
            .await
            .map_err(|e| {
                SqlerError::execution_with_source(
                    format!("Failed to check advisory lock: {}", e),
                    e.into(),
                )
            })?;

        if result.0 {
            tracing::debug!("Migration lock acquired");
            return Ok(());
        }

        // Check if we've exceeded the timeout
        if start.elapsed() >= timeout {
            return Err(SqlerError::lock_contention(format!(
                "Could not acquire migration lock within {} seconds. Another sqler migrate may be running.",
                timeout.as_secs()
            )));
        }

        // Wait a bit before trying again
        tracing::trace!("Lock not available, waiting {}ms", poll_interval.as_millis());
        tokio::time::sleep(poll_interval).await;
    }
}

/// Release the advisory lock for migration operations
///
/// This is called automatically when the connection closes, but explicit
/// release is preferred for clarity and immediate availability.
pub async fn release_migration_lock(db: &Db) -> Result<(), SqlerError> {
    tracing::debug!("Releasing migration lock");

    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(SQLER_LOCK_ID)
        .execute(db)
        .await
        .map_err(|e| {
            SqlerError::execution_with_source(
                format!("Failed to release advisory lock: {}", e),
                e.into(),
            )
        })?;

    Ok(())
}

// ============================================================================
// Tracking Table Management
// ============================================================================

/// Ensures the tracking table exists, creating it if necessary
pub async fn ensure_tracking_table(db: &Db) -> Result<()> {
    let sql = r#"
        CREATE TABLE IF NOT EXISTS _sqler_migrations (
            id SERIAL PRIMARY KEY,
            filename TEXT NOT NULL UNIQUE,
            checksum TEXT NOT NULL,
            applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
    "#;

    sqlx::query(sql)
        .execute(db)
        .await
        .context("Failed to create migration tracking table. Ensure the database user has CREATE TABLE permissions.")?;

    Ok(())
}

/// Get all applied migrations from the tracking table
pub async fn get_applied_migrations(db: &Db) -> Result<Vec<MigrationRecord>> {
    let rows = sqlx::query_as::<_, (i32, String, String, DateTime<Utc>)>(
        "SELECT id, filename, checksum, applied_at FROM _sqler_migrations ORDER BY filename",
    )
    .fetch_all(db)
    .await
    .context("Failed to fetch applied migrations")?;

    Ok(rows
        .into_iter()
        .map(|(id, filename, checksum, applied_at)| MigrationRecord {
            id,
            filename,
            checksum,
            applied_at,
        })
        .collect())
}

/// Check if a specific migration has been applied (by filename)
pub async fn get_migration_record(db: &Db, filename: &str) -> Result<Option<MigrationRecord>> {
    let row = sqlx::query_as::<_, (i32, String, String, DateTime<Utc>)>(
        "SELECT id, filename, checksum, applied_at FROM _sqler_migrations WHERE filename = $1",
    )
    .bind(filename)
    .fetch_optional(db)
    .await
    .context("Failed to check migration status")?;

    Ok(row.map(|(id, filename, checksum, applied_at)| MigrationRecord {
        id,
        filename,
        checksum,
        applied_at,
    }))
}

/// Record a newly applied migration
pub async fn record_migration(db: &Db, filename: &str, checksum: &str) -> Result<()> {
    sqlx::query("INSERT INTO _sqler_migrations (filename, checksum) VALUES ($1, $2)")
        .bind(filename)
        .bind(checksum)
        .execute(db)
        .await
        .with_context(|| {
            format!(
                "Failed to record migration {}. It may have been applied by another process.",
                filename
            )
        })?;

    Ok(())
}

/// Record a newly applied migration within a transaction
pub async fn record_migration_in_transaction<'c>(
    tx: &mut sqlx::Transaction<'c, sqlx::Postgres>,
    filename: &str,
    checksum: &str,
) -> Result<()> {
    use sqlx::Acquire;

    let conn = tx.acquire().await?;
    sqlx::query("INSERT INTO _sqler_migrations (filename, checksum) VALUES ($1, $2)")
        .bind(filename)
        .bind(checksum)
        .execute(&mut *conn)
        .await
        .with_context(|| {
            format!(
                "Failed to record migration {}. It may have been applied by another process.",
                filename
            )
        })?;

    Ok(())
}

/// Update checksum for a re-run migration (used with --force)
pub async fn update_migration_checksum(db: &Db, filename: &str, checksum: &str) -> Result<()> {
    sqlx::query(
        "UPDATE _sqler_migrations SET checksum = $1, applied_at = NOW() WHERE filename = $2",
    )
    .bind(checksum)
    .bind(filename)
    .execute(db)
    .await
    .with_context(|| format!("Failed to update migration checksum for {}", filename))?;

    Ok(())
}

/// Delete a migration record (used during rollback)
pub async fn delete_migration_record(db: &Db, filename: &str) -> Result<()> {
    let result = sqlx::query("DELETE FROM _sqler_migrations WHERE filename = $1")
        .bind(filename)
        .execute(db)
        .await
        .with_context(|| format!("Failed to delete migration record for {}", filename))?;

    if result.rows_affected() == 0 {
        return Err(anyhow::anyhow!(
            "Migration '{}' was not found in tracking table",
            filename
        ));
    }

    Ok(())
}

/// Get applied migrations ordered by applied_at DESC (most recent first)
///
/// Used for rollback operations to determine which migrations to undo.
pub async fn get_applied_migrations_ordered(db: &Db) -> Result<Vec<MigrationRecord>> {
    let rows = sqlx::query_as::<_, (i32, String, String, DateTime<Utc>)>(
        "SELECT id, filename, checksum, applied_at FROM _sqler_migrations ORDER BY applied_at DESC, id DESC",
    )
    .fetch_all(db)
    .await
    .context("Failed to fetch applied migrations")?;

    Ok(rows
        .into_iter()
        .map(|(id, filename, checksum, applied_at)| MigrationRecord {
            id,
            filename,
            checksum,
            applied_at,
        })
        .collect())
}

/// Calculate SHA-256 checksum of a file
pub fn calculate_checksum(file_path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};

    let content = std::fs::read(file_path)
        .with_context(|| format!("Failed to read migration file: {}", file_path.display()))?;

    let mut hasher = Sha256::new();
    hasher.update(&content);
    let result = hasher.finalize();

    Ok(format!("{:x}", result))
}

/// Get the relative path from migrations directory for storage in tracking table
pub fn get_relative_migration_path(migrations_dir: &Path, file_path: &Path) -> String {
    file_path
        .strip_prefix(migrations_dir)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| {
            file_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| file_path.to_string_lossy().to_string())
        })
}

/// Determine migration status by comparing against tracking table
pub async fn get_migration_status(
    db: &Db,
    filename: &str,
    current_checksum: &str,
) -> Result<MigrationStatus> {
    match get_migration_record(db, filename).await? {
        None => Ok(MigrationStatus::Pending),
        Some(record) => {
            if record.checksum == current_checksum {
                Ok(MigrationStatus::Applied)
            } else {
                Ok(MigrationStatus::Modified {
                    old_checksum: record.checksum,
                    new_checksum: current_checksum.to_string(),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::{NamedTempFile, TempDir};

    #[test]
    fn test_calculate_checksum_consistent() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "SELECT 1;").unwrap();

        let checksum1 = calculate_checksum(file.path()).unwrap();
        let checksum2 = calculate_checksum(file.path()).unwrap();

        assert_eq!(checksum1, checksum2);
        assert_eq!(checksum1.len(), 64); // SHA-256 hex is 64 chars
    }

    #[test]
    fn test_calculate_checksum_different_content() {
        let mut file1 = NamedTempFile::new().unwrap();
        writeln!(file1, "SELECT 1;").unwrap();

        let mut file2 = NamedTempFile::new().unwrap();
        writeln!(file2, "SELECT 2;").unwrap();

        let checksum1 = calculate_checksum(file1.path()).unwrap();
        let checksum2 = calculate_checksum(file2.path()).unwrap();

        assert_ne!(checksum1, checksum2);
    }

    #[test]
    fn test_calculate_checksum_nonexistent_file() {
        let result = calculate_checksum(Path::new("/nonexistent/file.sql"));
        assert!(result.is_err());
    }

    #[test]
    fn test_get_relative_migration_path_simple() {
        let migrations_dir = Path::new("/project/sql/migrations");
        let file_path = Path::new("/project/sql/migrations/01-schema.sql");

        let relative = get_relative_migration_path(migrations_dir, file_path);
        assert_eq!(relative, "01-schema.sql");
    }

    #[test]
    fn test_get_relative_migration_path_subdirectory() {
        let migrations_dir = Path::new("/project/sql/migrations");
        let file_path = Path::new("/project/sql/migrations/features/02-billing.sql");

        let relative = get_relative_migration_path(migrations_dir, file_path);
        assert_eq!(relative, "features/02-billing.sql");
    }

    #[test]
    fn test_get_relative_migration_path_with_real_paths() {
        let temp_dir = TempDir::new().unwrap();
        let migrations_dir = temp_dir.path().join("migrations");
        std::fs::create_dir_all(&migrations_dir).unwrap();

        let file_path = migrations_dir.join("01-test.sql");
        std::fs::write(&file_path, "SELECT 1;").unwrap();

        let relative = get_relative_migration_path(&migrations_dir, &file_path);
        assert_eq!(relative, "01-test.sql");
    }

    #[test]
    fn test_migration_status_equality() {
        assert_eq!(MigrationStatus::Pending, MigrationStatus::Pending);
        assert_eq!(MigrationStatus::Applied, MigrationStatus::Applied);
        assert_ne!(MigrationStatus::Pending, MigrationStatus::Applied);

        let modified1 = MigrationStatus::Modified {
            old_checksum: "abc".to_string(),
            new_checksum: "def".to_string(),
        };
        let modified2 = MigrationStatus::Modified {
            old_checksum: "abc".to_string(),
            new_checksum: "def".to_string(),
        };
        assert_eq!(modified1, modified2);
    }
}
