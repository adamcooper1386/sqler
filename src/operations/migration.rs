//! Database migration operations
//!
//! This module handles running database migrations with tracking support.

use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

use crate::connection::{log_env_diagnostics, new_db_pool, Db};
use crate::file_utils::{
    find_down_migration, find_sql_file_recursive, get_migration_base_name, get_sql_dir,
    list_sql_files_recursive,
};
use crate::operations::common::{execute_sql_file, execute_sql_file_in_transaction, preview_sql_file};
use crate::operations::tracking::{
    calculate_checksum, delete_migration_record, ensure_tracking_table, get_applied_migrations,
    get_applied_migrations_ordered, get_migration_status, get_relative_migration_path,
    record_migration, record_migration_in_transaction, update_migration_checksum, MigrationRecord,
    MigrationStatus,
};

/// Run migrations (all or specific file) with tracking support
pub async fn migrate(
    db_url: &str,
    filename: Option<String>,
    force: bool,
    status: bool,
    transaction: bool,
    dry_run: bool,
    verbose: bool,
) -> Result<()> {
    let sql_dir = get_sql_dir()?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(anyhow::anyhow!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        ));
    }

    // For dry-run, we still need to connect to check migration status
    // (unless we're just listing files without tracking info)
    let db = match new_db_pool(db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to database for migrations: {}",
                e
            ));
        }
    };

    // Ensure tracking table exists
    ensure_tracking_table(&db).await?;

    // Handle --status mode
    if status {
        return show_migration_status(&db, &migrations_dir).await;
    }

    // Validate --force usage
    if force && filename.is_none() {
        return Err(anyhow::anyhow!(
            "--force requires a specific migration pattern to avoid accidentally re-running all migrations"
        ));
    }

    // Validate --force with --dry-run
    if force && dry_run {
        return Err(anyhow::anyhow!(
            "--force and --dry-run cannot be used together"
        ));
    }

    // Validate --transaction with --force
    if transaction && force {
        return Err(anyhow::anyhow!(
            "--transaction and --force cannot be used together"
        ));
    }

    let migration_files: Vec<PathBuf> = if let Some(ref pattern) = filename {
        // Run specific migration (now with recursive search)
        debug!("Looking for migration matching pattern: {}", pattern);
        match find_sql_file_recursive(&migrations_dir, pattern)? {
            Some(file) => vec![file],
            None => {
                return Err(anyhow::anyhow!(
                    "Migration file not found matching pattern: {}",
                    pattern
                ))
            }
        }
    } else {
        // Run all migrations (now with recursive search)
        if dry_run {
            info!("[DRY-RUN] Checking migrations...");
        } else {
            info!("Checking migrations...");
        }
        list_sql_files_recursive(&migrations_dir, None)?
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
        let relative_path = get_relative_migration_path(&migrations_dir, &migration_file);
        let checksum = calculate_checksum(&migration_file)?;

        let migration_status = get_migration_status(&db, &relative_path, &checksum).await?;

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
                    execute_sql_file(&db, &migration_file).await?;
                    update_migration_checksum(&db, &relative_path, &new_checksum).await?;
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
                preview_sql_file(file, verbose)?;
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
        let mut tx = db.begin().await?;

        for (file, relative_path, checksum) in &pending {
            info!("  Running: {}", relative_path);
            execute_sql_file_in_transaction(&mut tx, file).await?;
            record_migration_in_transaction(&mut tx, relative_path, checksum).await?;
            debug!("  Completed: {}", relative_path);
        }

        tx.commit().await?;
        info!("Transaction committed successfully");
        pending.len()
    } else {
        // Normal mode: one at a time
        let mut count = 0;
        for (file, relative_path, checksum) in &pending {
            info!("Running migration: {}", relative_path);
            execute_sql_file(&db, file).await?;
            record_migration(&db, relative_path, checksum).await?;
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
async fn show_migration_status(db: &Db, migrations_dir: &Path) -> Result<()> {
    let applied = get_applied_migrations(db).await?;
    let files = list_sql_files_recursive(migrations_dir, None)?;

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
        let checksum = calculate_checksum(file)?;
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
pub async fn migrate_down(
    db_url: &str,
    count: Option<usize>,
    to_pattern: Option<String>,
    dry_run: bool,
    verbose: bool,
) -> Result<()> {
    let sql_dir = get_sql_dir()?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(anyhow::anyhow!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        ));
    }

    let db = match new_db_pool(db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to database for rollback: {}",
                e
            ));
        }
    };

    // Ensure tracking table exists
    ensure_tracking_table(&db).await?;

    // Get applied migrations in reverse order (most recent first)
    let applied = get_applied_migrations_ordered(&db).await?;

    if applied.is_empty() {
        return Err(anyhow::anyhow!("No migrations to roll back"));
    }

    // Determine which migrations to roll back
    let migrations_to_rollback: Vec<&MigrationRecord> = if let Some(ref pattern) = to_pattern {
        // Roll back to specific migration (exclusive)
        let target_idx = find_migration_by_pattern(&applied, pattern)?;
        // Roll back all migrations before the target (indexes 0 to target_idx-1)
        if target_idx == 0 {
            return Err(anyhow::anyhow!(
                "Migration '{}' is the most recently applied - nothing to roll back",
                applied[0].filename
            ));
        }
        applied[..target_idx].iter().collect()
    } else {
        // Roll back N migrations (default: 1)
        let n = count.unwrap_or(1);
        if n > applied.len() {
            return Err(anyhow::anyhow!(
                "Cannot roll back {} migrations, only {} are applied",
                n,
                applied.len()
            ));
        }
        applied[..n].iter().collect()
    };

    if migrations_to_rollback.is_empty() {
        info!("No migrations to roll back");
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
        let up_file = find_up_migration_file(&migrations_dir, &record.filename)?;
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
                        preview_sql_file(&down_path, verbose)?;
                    }
                } else {
                    info!("Rolling back: {}", record.filename);
                    execute_sql_file(&db, &down_path).await?;
                    delete_migration_record(&db, &record.filename).await?;
                    debug!("Successfully rolled back: {}", record.filename);
                    rolled_back_count += 1;
                }
            }
            None => {
                return Err(anyhow::anyhow!(
                    "Migration '{}' has no rollback file. Expected: {}.down.sql",
                    record.filename,
                    get_migration_base_name(&up_file)
                ));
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
    use std::fs;
    use tempfile::TempDir;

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
