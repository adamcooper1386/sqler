//! Database migration operations
//!
//! This module handles running database migrations with tracking support.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use tracing::{debug, info, warn};

use crate::connection::{log_env_diagnostics, new_db_pool_with_options, Db};
use crate::error::SqlerError;
use crate::file_utils::{
    find_down_migration, find_sql_file_recursive, get_migration_base_name, get_sql_dir,
    list_sql_files_recursive,
};
use crate::operations::common::{execute_sql_file, execute_sql_file_in_transaction, preview_sql_file};
use crate::operations::tracking::{
    acquire_migration_lock, calculate_checksum, delete_migration_record, ensure_tracking_table,
    get_applied_migrations, get_applied_migrations_ordered, get_migration_status,
    get_relative_migration_path, record_migration, record_migration_in_transaction,
    release_migration_lock, update_migration_checksum, MigrationRecord, MigrationStatus,
};
use crate::output::{MigrationInfo, MigrationState};

/// Complete comparison of migration files on disk with the tracking ledger.
#[derive(Debug)]
pub struct CheckReport {
    pub migrations: Vec<MigrationInfo>,
    pub applied: usize,
    pub pending: usize,
    pub modified: usize,
    pub missing: usize,
    pub passed: bool,
    pub failure_message: Option<String>,
}

/// Classify migration files and ledger rows without performing any I/O.
pub fn classify_check(
    disk: &[(String, String)],
    ledger: Option<&[MigrationRecord]>,
) -> CheckReport {
    let table_exists = ledger.is_some();
    let ledger_map: HashMap<&str, &MigrationRecord> = ledger
        .unwrap_or_default()
        .iter()
        .map(|record| (record.filename.as_str(), record))
        .collect();
    let disk_filenames: HashSet<&str> =
        disk.iter().map(|(filename, _)| filename.as_str()).collect();

    let mut migrations = Vec::with_capacity(disk.len() + ledger_map.len());
    let mut applied = 0;
    let mut pending = 0;
    let mut modified = 0;
    let mut missing = 0;

    for (filename, checksum) in disk {
        let (state, applied_at) = match ledger_map.get(filename.as_str()) {
            Some(record) if record.checksum == *checksum => {
                applied += 1;
                (
                    MigrationState::Applied,
                    Some(record.applied_at.to_rfc3339()),
                )
            }
            Some(record) => {
                modified += 1;
                (
                    MigrationState::Modified,
                    Some(record.applied_at.to_rfc3339()),
                )
            }
            None => {
                pending += 1;
                (MigrationState::Pending, None)
            }
        };

        migrations.push(MigrationInfo {
            filename: filename.clone(),
            state,
            checksum: checksum.clone(),
            applied_at,
            has_rollback: None,
            duration_ms: None,
        });
    }

    if let Some(records) = ledger {
        for record in records {
            if !disk_filenames.contains(record.filename.as_str()) {
                missing += 1;
                migrations.push(MigrationInfo {
                    filename: record.filename.clone(),
                    state: MigrationState::Missing,
                    checksum: record.checksum.clone(),
                    applied_at: Some(record.applied_at.to_rfc3339()),
                    has_rollback: None,
                    duration_ms: None,
                });
            }
        }
    }

    let passed = table_exists && pending == 0 && modified == 0 && missing == 0;
    let failure_message = if !table_exists {
        Some("The _sqler_migrations tracking table does not exist".to_string())
    } else if passed {
        None
    } else {
        Some(format!(
            "{} pending, {} modified, {} missing",
            pending, modified, missing
        ))
    };

    CheckReport {
        migrations,
        applied,
        pending,
        modified,
        missing,
        passed,
        failure_message,
    }
}

/// Verify that forward migration files and tracking rows match exactly.
///
/// This operation is strictly read-only: it neither creates the tracking table
/// nor acquires the migration advisory lock.
pub async fn migrate_check(
    db_url: &str,
    connect_timeout: Option<Duration>,
    statement_timeout: Option<Duration>,
) -> Result<CheckReport, SqlerError> {
    let sql_dir = get_sql_dir().map_err(SqlerError::from)?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(SqlerError::execution(format!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        )));
    }

    let db = match new_db_pool_with_options(db_url, 5, connect_timeout, statement_timeout).await {
        Ok(pool) => pool,
        Err(error) => {
            log_env_diagnostics();
            return Err(error);
        }
    };

    let table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('_sqler_migrations') IS NOT NULL")
            .fetch_one(&db)
            .await
            .map_err(SqlerError::from)?;

    let ledger = if table_exists {
        Some(
            get_applied_migrations(&db)
                .await
                .map_err(SqlerError::from)?,
        )
    } else {
        None
    };

    let files =
        list_sql_files_recursive(&migrations_dir, None).map_err(SqlerError::from)?;
    let disk = files
        .iter()
        .map(|file| {
            Ok((
                get_relative_migration_path(&migrations_dir, file),
                calculate_checksum(file).map_err(SqlerError::from)?,
            ))
        })
        .collect::<Result<Vec<_>, SqlerError>>()?;

    Ok(classify_check(&disk, ledger.as_deref()))
}

/// Run migrations (all or specific file) with tracking support
#[allow(clippy::too_many_arguments)]
pub async fn migrate(
    db_url: &str,
    filename: Option<String>,
    force: bool,
    status: bool,
    transaction: bool,
    no_lock: bool,
    lock_timeout: Option<u64>,
    connect_timeout: Option<Duration>,
    statement_timeout: Option<Duration>,
    dry_run: bool,
    verbose: bool,
    json: bool,
) -> Result<(), SqlerError> {
    let sql_dir = get_sql_dir().map_err(SqlerError::from)?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(SqlerError::execution(format!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        )));
    }

    // For dry-run, we still need to connect to check migration status
    // (unless we're just listing files without tracking info)
    let db = match new_db_pool_with_options(db_url, 5, connect_timeout, statement_timeout).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(e);
        }
    };

    // Acquire advisory lock (unless --no-lock)
    if !no_lock && !dry_run && !status {
        let lock_timeout = lock_timeout.map(Duration::from_secs);
        acquire_migration_lock(&db, lock_timeout).await?;
    }

    // Use a helper to ensure lock is released on all exit paths
    let result = migrate_inner(
        &db,
        &migrations_dir,
        filename,
        force,
        status,
        transaction,
        dry_run,
        verbose,
        json,
    )
    .await;

    // Release lock if we acquired it
    if !no_lock && !dry_run && !status {
        let _ = release_migration_lock(&db).await; // Best effort
    }

    result
}

/// Inner migration logic (separated to ensure lock release)
#[allow(clippy::too_many_arguments)]
async fn migrate_inner(
    db: &Db,
    migrations_dir: &Path,
    filename: Option<String>,
    force: bool,
    status: bool,
    transaction: bool,
    dry_run: bool,
    verbose: bool,
    json: bool,
) -> Result<(), SqlerError> {
    // Ensure tracking table exists
    ensure_tracking_table(db).await.map_err(SqlerError::from)?;

    // Handle --status mode
    if status {
        // In JSON mode, skip the human-readable status output
        // The main handler will output JSON
        if json {
            return Ok(());
        }
        return show_migration_status(db, migrations_dir).await;
    }

    // Validate --force usage
    if force && filename.is_none() {
        return Err(SqlerError::execution(
            "--force requires a specific migration pattern to avoid accidentally re-running all migrations"
        ));
    }

    // Validate --force with --dry-run
    if force && dry_run {
        return Err(SqlerError::execution(
            "--force and --dry-run cannot be used together"
        ));
    }

    // Validate --transaction with --force
    if transaction && force {
        return Err(SqlerError::execution(
            "--transaction and --force cannot be used together"
        ));
    }

    let migration_files: Vec<PathBuf> = if let Some(ref pattern) = filename {
        // Run specific migration (now with recursive search)
        debug!("Looking for migration matching pattern: {}", pattern);
        match find_sql_file_recursive(migrations_dir, pattern).map_err(SqlerError::from)? {
            Some(file) => vec![file],
            None => {
                return Err(SqlerError::execution(format!(
                    "Migration file not found matching pattern: {}",
                    pattern
                )))
            }
        }
    } else {
        // Run all migrations (now with recursive search)
        if dry_run {
            info!("[DRY-RUN] Checking migrations...");
        } else {
            info!("Checking migrations...");
        }
        list_sql_files_recursive(migrations_dir, None).map_err(SqlerError::from)?
    };

    if migration_files.is_empty() {
        info!("No migration files found");
        return Ok(());
    }

    // First pass: categorize all migrations
    let mut pending: Vec<(PathBuf, String, String)> = Vec::new(); // (file, relative_path, checksum)
    let mut skipped_count = 0;
    let mut modified_count = 0;

    for migration_file in migration_files {
        let relative_path = get_relative_migration_path(migrations_dir, &migration_file);
        let checksum = calculate_checksum(&migration_file).map_err(SqlerError::from)?;

        let migration_status = get_migration_status(db, &relative_path, &checksum)
            .await
            .map_err(SqlerError::from)?;

        match migration_status {
            MigrationStatus::Pending => {
                pending.push((migration_file, relative_path, checksum));
            }
            MigrationStatus::Applied => {
                debug!("Skipping already applied: {}", relative_path);
                skipped_count += 1;
            }
            MigrationStatus::Modified {
                old_checksum,
                new_checksum,
            } => {
                if force {
                    info!("Force re-running modified migration: {}", relative_path);
                    execute_sql_file(db, &migration_file)
                        .await
                        .map_err(SqlerError::from)?;
                    update_migration_checksum(db, &relative_path, &new_checksum)
                        .await
                        .map_err(SqlerError::from)?;
                    debug!("Successfully re-applied migration: {}", relative_path);
                } else {
                    warn!(
                        "Migration {} has been modified since it was applied",
                        relative_path
                    );
                    warn!(
                        "  Checksum: {} -> {}",
                        &old_checksum[..8.min(old_checksum.len())],
                        &new_checksum[..8.min(new_checksum.len())]
                    );
                    warn!("  Use --force {} to re-run this migration", relative_path);
                    modified_count += 1;
                }
            }
        }
    }

    // Handle dry-run
    if dry_run {
        for (file, relative_path, _) in &pending {
            info!("[DRY-RUN] Would apply: {}", relative_path);
            if verbose {
                preview_sql_file(file, verbose).map_err(SqlerError::from)?;
            }
        }
        if !pending.is_empty() {
            info!(
                "[DRY-RUN] Would apply {} migration{}, {} already applied, {} modified",
                pending.len(),
                if pending.len() == 1 { "" } else { "s" },
                skipped_count,
                modified_count
            );
        } else if skipped_count > 0 {
            info!("[DRY-RUN] All {} migrations already applied", skipped_count);
        }
        return Ok(());
    }

    // Execute pending migrations
    let applied_count = if pending.is_empty() {
        0
    } else if transaction {
        // Transaction mode: all-or-nothing
        info!(
            "Running {} migration{} in transaction...",
            pending.len(),
            if pending.len() == 1 { "" } else { "s" }
        );
        let mut tx = db.begin().await.map_err(SqlerError::from)?;

        for (file, relative_path, checksum) in &pending {
            info!("  Running: {}", relative_path);
            execute_sql_file_in_transaction(&mut tx, file)
                .await
                .map_err(SqlerError::from)?;
            record_migration_in_transaction(&mut tx, relative_path, checksum)
                .await
                .map_err(SqlerError::from)?;
            debug!("  Completed: {}", relative_path);
        }

        tx.commit().await.map_err(SqlerError::from)?;
        info!("Transaction committed successfully");
        pending.len()
    } else {
        // Normal mode: one at a time
        let mut count = 0;
        for (file, relative_path, checksum) in &pending {
            info!("Running migration: {}", relative_path);
            execute_sql_file(db, file).await.map_err(SqlerError::from)?;
            record_migration(db, relative_path, checksum)
                .await
                .map_err(SqlerError::from)?;
            debug!("Successfully completed migration: {}", relative_path);
            count += 1;
        }
        count
    };

    // Summary
    if applied_count > 0 || modified_count > 0 {
        info!(
            "Migration complete: {} applied, {} skipped, {} modified{}",
            applied_count,
            skipped_count,
            modified_count,
            if modified_count > 0 {
                " (need --force)"
            } else {
                ""
            }
        );
    } else if skipped_count > 0 {
        info!("All {} migrations already applied", skipped_count);
    }

    Ok(())
}

/// Display migration status without executing
async fn show_migration_status(db: &Db, migrations_dir: &Path) -> Result<(), SqlerError> {
    let applied = get_applied_migrations(db).await.map_err(SqlerError::from)?;
    let files = list_sql_files_recursive(migrations_dir, None).map_err(SqlerError::from)?;

    // Build a map of applied migrations
    let applied_map: HashMap<String, MigrationRecord> = applied
        .into_iter()
        .map(|r| (r.filename.clone(), r))
        .collect();

    println!("Migration Status:");
    println!("{:-<72}", "");

    let mut pending_count = 0;
    let mut applied_count = 0;
    let mut modified_count = 0;
    let mut with_rollback_count = 0;

    for file in &files {
        let relative_path = get_relative_migration_path(migrations_dir, file);
        let checksum = calculate_checksum(file).map_err(SqlerError::from)?;
        let has_down = find_down_migration(file).is_some();
        let rollback_indicator = if has_down {
            with_rollback_count += 1;
            "[down: yes]"
        } else {
            "[down: no] "
        };

        match applied_map.get(&relative_path) {
            Some(record) => {
                if record.checksum == checksum {
                    println!(
                        "  [applied]  {:36} ({}) {}",
                        relative_path,
                        record.applied_at.format("%Y-%m-%d %H:%M"),
                        rollback_indicator
                    );
                    applied_count += 1;
                } else {
                    println!(
                        "  [modified] {:36} (checksum mismatch)   {}",
                        relative_path, rollback_indicator
                    );
                    modified_count += 1;
                }
            }
            None => {
                println!(
                    "  [pending]  {:36}                    {}",
                    relative_path, rollback_indicator
                );
                pending_count += 1;
            }
        }
    }

    // Check for migrations in DB but not on disk
    for (filename, record) in &applied_map {
        let file_exists = files
            .iter()
            .any(|f| get_relative_migration_path(migrations_dir, f) == *filename);
        if !file_exists {
            println!(
                "  [missing]  {:36} (was applied {})      [down: ?]",
                filename,
                record.applied_at.format("%Y-%m-%d %H:%M")
            );
        }
    }

    println!("{:-<72}", "");
    println!(
        "Summary: {} pending, {} applied, {} modified | {} with rollback",
        pending_count, applied_count, modified_count, with_rollback_count
    );

    Ok(())
}

/// Roll back applied migrations
///
/// Rolls back migrations in reverse order of application (most recent first).
/// Each rolled-back migration has its tracking record deleted, making it "pending" again.
#[allow(clippy::too_many_arguments)]
pub async fn migrate_down(
    db_url: &str,
    count: Option<usize>,
    to_pattern: Option<String>,
    no_lock: bool,
    lock_timeout: Option<u64>,
    connect_timeout: Option<Duration>,
    statement_timeout: Option<Duration>,
    dry_run: bool,
    verbose: bool,
) -> Result<(), SqlerError> {
    let sql_dir = get_sql_dir().map_err(SqlerError::from)?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(SqlerError::execution(format!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        )));
    }

    let db = match new_db_pool_with_options(db_url, 5, connect_timeout, statement_timeout).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(e);
        }
    };

    // Acquire advisory lock (unless --no-lock)
    if !no_lock && !dry_run {
        let lock_timeout = lock_timeout.map(Duration::from_secs);
        acquire_migration_lock(&db, lock_timeout).await?;
    }

    // Ensure tracking table exists
    ensure_tracking_table(&db).await.map_err(SqlerError::from)?;

    // Get applied migrations in reverse order (most recent first)
    let applied = get_applied_migrations_ordered(&db)
        .await
        .map_err(SqlerError::from)?;

    if applied.is_empty() {
        // Release lock before returning
        if !no_lock && !dry_run {
            let _ = release_migration_lock(&db).await;
        }
        return Err(SqlerError::execution("No migrations to roll back"));
    }

    // Determine which migrations to roll back
    let migrations_to_rollback: Vec<&MigrationRecord> = if let Some(ref pattern) = to_pattern {
        // Roll back to specific migration (exclusive)
        let target_idx = find_migration_by_pattern(&applied, pattern).map_err(SqlerError::from)?;
        // Roll back all migrations before the target (indexes 0 to target_idx-1)
        if target_idx == 0 {
            if !no_lock && !dry_run {
                let _ = release_migration_lock(&db).await;
            }
            return Err(SqlerError::execution(format!(
                "Migration '{}' is the most recently applied - nothing to roll back",
                applied[0].filename
            )));
        }
        applied[..target_idx].iter().collect()
    } else {
        // Roll back N migrations (default: 1)
        let n = count.unwrap_or(1);
        if n > applied.len() {
            if !no_lock && !dry_run {
                let _ = release_migration_lock(&db).await;
            }
            return Err(SqlerError::execution(format!(
                "Cannot roll back {} migrations, only {} are applied",
                n,
                applied.len()
            )));
        }
        applied[..n].iter().collect()
    };

    if migrations_to_rollback.is_empty() {
        info!("No migrations to roll back");
        if !no_lock && !dry_run {
            let _ = release_migration_lock(&db).await;
        }
        return Ok(());
    }

    if dry_run {
        info!(
            "[DRY-RUN] Would roll back {} migration{}:",
            migrations_to_rollback.len(),
            if migrations_to_rollback.len() == 1 {
                ""
            } else {
                "s"
            }
        );
    }

    let mut rolled_back_count = 0;

    for (idx, record) in migrations_to_rollback.iter().enumerate() {
        // Find the up migration file to locate the down file
        let up_file =
            find_up_migration_file(&migrations_dir, &record.filename).map_err(SqlerError::from)?;
        let down_file = find_down_migration(&up_file);

        match down_file {
            Some(down_path) => {
                if dry_run {
                    let down_relative = get_relative_migration_path(&migrations_dir, &down_path);
                    info!(
                        "  {}. {} (down file: {})",
                        idx + 1,
                        record.filename,
                        down_relative
                    );
                    if verbose {
                        preview_sql_file(&down_path, verbose).map_err(SqlerError::from)?;
                    }
                } else {
                    info!("Rolling back: {}", record.filename);
                    execute_sql_file(&db, &down_path)
                        .await
                        .map_err(SqlerError::from)?;
                    delete_migration_record(&db, &record.filename)
                        .await
                        .map_err(SqlerError::from)?;
                    debug!("Successfully rolled back: {}", record.filename);
                    rolled_back_count += 1;
                }
            }
            None => {
                if !no_lock && !dry_run {
                    let _ = release_migration_lock(&db).await;
                }
                return Err(SqlerError::execution(format!(
                    "Migration '{}' has no rollback file. Expected: {}.down.sql",
                    record.filename,
                    get_migration_base_name(&up_file)
                )));
            }
        }
    }

    if !dry_run && rolled_back_count > 0 {
        info!(
            "Rolled back {} migration{}",
            rolled_back_count,
            if rolled_back_count == 1 { "" } else { "s" }
        );
    }

    // Release lock
    if !no_lock && !dry_run {
        let _ = release_migration_lock(&db).await;
    }

    Ok(())
}

/// Find a migration in the applied list by pattern
fn find_migration_by_pattern(applied: &[MigrationRecord], pattern: &str) -> Result<usize> {
    // Try exact filename match first
    if let Some(idx) = applied.iter().position(|r| r.filename == pattern) {
        return Ok(idx);
    }

    // Try matching by base name or prefix
    let matches: Vec<(usize, &MigrationRecord)> = applied
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let base = get_migration_base_name(Path::new(&r.filename));
            r.filename.starts_with(pattern)
                || base.starts_with(pattern)
                || r.filename.contains(&format!("-{}", pattern))
                || r.filename.contains(&format!("/{}", pattern))
        })
        .collect();

    match matches.len() {
        0 => Err(anyhow::anyhow!(
            "No applied migration matches pattern '{}'",
            pattern
        )),
        1 => Ok(matches[0].0),
        _ => {
            let names: Vec<&str> = matches.iter().map(|(_, r)| r.filename.as_str()).collect();
            Err(anyhow::anyhow!(
                "Multiple applied migrations match pattern '{}': {}",
                pattern,
                names.join(", ")
            ))
        }
    }
}

/// Find the up migration file on disk given a tracked filename
fn find_up_migration_file(migrations_dir: &Path, tracked_filename: &str) -> Result<PathBuf> {
    // The tracked filename is relative to migrations_dir
    let direct_path = migrations_dir.join(tracked_filename);
    if direct_path.exists() {
        return Ok(direct_path);
    }

    // Try with .up.sql extension if the tracked name doesn't have it
    // (for migrations tracked as "01-users.sql" that might now be "01-users.up.sql")
    let base_name = get_migration_base_name(Path::new(tracked_filename));
    let parent = Path::new(tracked_filename)
        .parent()
        .unwrap_or(Path::new(""));
    let up_path = migrations_dir.join(parent).join(format!("{}.up.sql", base_name));
    if up_path.exists() {
        return Ok(up_path);
    }

    // Try plain .sql if tracked with .up.sql
    let plain_path = migrations_dir.join(parent).join(format!("{}.sql", base_name));
    if plain_path.exists() {
        return Ok(plain_path);
    }

    Err(anyhow::anyhow!(
        "Cannot find migration file for '{}'. Expected at: {}",
        tracked_filename,
        direct_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::types::chrono::Utc;
    use std::fs;
    use tempfile::TempDir;

    fn record(filename: &str, checksum: &str) -> MigrationRecord {
        MigrationRecord {
            id: 1,
            filename: filename.to_string(),
            checksum: checksum.to_string(),
            applied_at: Utc::now(),
        }
    }

    #[test]
    fn classify_check_exact_match_passes() {
        let disk = vec![("01.sql".to_string(), "same".to_string())];
        let ledger = vec![record("01.sql", "same")];
        let report = classify_check(&disk, Some(&ledger));

        assert!(report.passed);
        assert_eq!(report.applied, 1);
        assert_eq!(report.pending, 0);
        assert_eq!(report.modified, 0);
        assert_eq!(report.missing, 0);
        assert_eq!(report.migrations[0].state, MigrationState::Applied);
        assert!(report.migrations[0].applied_at.is_some());
    }

    #[test]
    fn classify_check_finds_pending_file() {
        let disk = vec![("01.sql".to_string(), "checksum".to_string())];
        let report = classify_check(&disk, Some(&[]));

        assert!(!report.passed);
        assert_eq!(report.pending, 1);
        assert_eq!(report.migrations[0].state, MigrationState::Pending);
    }

    #[test]
    fn classify_check_finds_modified_checksum() {
        let disk = vec![("01.sql".to_string(), "current".to_string())];
        let ledger = vec![record("01.sql", "stored")];
        let report = classify_check(&disk, Some(&ledger));

        assert!(!report.passed);
        assert_eq!(report.modified, 1);
        assert_eq!(report.migrations[0].state, MigrationState::Modified);
        assert_eq!(report.migrations[0].checksum, "current");
    }

    #[test]
    fn classify_check_finds_ledger_only_migration() {
        let ledger = vec![record("deleted.sql", "stored")];
        let report = classify_check(&[], Some(&ledger));

        assert!(!report.passed);
        assert_eq!(report.missing, 1);
        assert_eq!(report.migrations[0].state, MigrationState::Missing);
        assert_eq!(report.migrations[0].checksum, "stored");
    }

    #[test]
    fn classify_check_absent_table_marks_all_files_pending() {
        let disk = vec![
            ("01.sql".to_string(), "one".to_string()),
            ("02.sql".to_string(), "two".to_string()),
        ];
        let report = classify_check(&disk, None);

        assert!(!report.passed);
        assert_eq!(report.pending, 2);
        assert_eq!(report.missing, 0);
        assert!(report
            .failure_message
            .as_deref()
            .is_some_and(|message| message.contains("_sqler_migrations")));
    }

    #[test]
    fn test_migrate_validates_directory() {
        // This would need async runtime and mock database
        // For now, just test that the function compiles

        let temp_dir = TempDir::new().unwrap();
        let migrations_dir = temp_dir.path().join("sql").join("migrations");
        fs::create_dir_all(&migrations_dir).unwrap();

        // Would need async test
        // let result = migrate(None, false, false).await;
    }
}
