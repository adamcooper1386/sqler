//! Database migration operations
//!
//! This module handles running database migrations with tracking support.

use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

use crate::connection::{log_env_diagnostics, new_db_pool, Db};
use crate::file_utils::{find_sql_file_recursive, get_sql_dir, list_sql_files_recursive};
use crate::operations::common::{execute_sql_file, preview_sql_file};
use crate::operations::tracking::{
    calculate_checksum, ensure_tracking_table, get_applied_migrations, get_migration_status,
    get_relative_migration_path, record_migration, update_migration_checksum, MigrationRecord,
    MigrationStatus,
};

/// Run migrations (all or specific file) with tracking support
pub async fn migrate(
    db_url: &str,
    filename: Option<String>,
    force: bool,
    status: bool,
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

    let mut applied_count = 0;
    let mut skipped_count = 0;
    let mut modified_count = 0;
    let mut would_apply_count = 0;

    for migration_file in migration_files {
        let relative_path = get_relative_migration_path(&migrations_dir, &migration_file);
        let checksum = calculate_checksum(&migration_file)?;

        let migration_status = get_migration_status(&db, &relative_path, &checksum).await?;

        match migration_status {
            MigrationStatus::Pending => {
                if dry_run {
                    preview_sql_file(&migration_file, verbose)?;
                    would_apply_count += 1;
                } else {
                    info!("Running migration: {}", relative_path);
                    execute_sql_file(&db, &migration_file).await?;
                    record_migration(&db, &relative_path, &checksum).await?;
                    debug!("Successfully completed migration: {}", relative_path);
                    applied_count += 1;
                }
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
                    applied_count += 1;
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

    // Summary
    if dry_run {
        if would_apply_count > 0 {
            info!(
                "[DRY-RUN] Would apply {} migration{}, {} already applied, {} modified",
                would_apply_count,
                if would_apply_count == 1 { "" } else { "s" },
                skipped_count,
                modified_count
            );
        } else if skipped_count > 0 {
            info!("[DRY-RUN] All {} migrations already applied", skipped_count);
        }
    } else if applied_count > 0 || modified_count > 0 {
        info!(
            "Migration complete: {} applied, {} skipped, {} modified (need --force)",
            applied_count, skipped_count, modified_count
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
    println!("{:-<60}", "");

    let mut pending_count = 0;
    let mut applied_count = 0;
    let mut modified_count = 0;

    for file in &files {
        let relative_path = get_relative_migration_path(migrations_dir, file);
        let checksum = calculate_checksum(file)?;

        match applied_map.get(&relative_path) {
            Some(record) => {
                if record.checksum == checksum {
                    println!(
                        "  [applied]  {:40} ({})",
                        relative_path,
                        record.applied_at.format("%Y-%m-%d %H:%M:%S")
                    );
                    applied_count += 1;
                } else {
                    println!("  [modified] {:40} (checksum mismatch)", relative_path);
                    modified_count += 1;
                }
            }
            None => {
                println!("  [pending]  {}", relative_path);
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
                "  [missing]  {:40} (file deleted, was applied {})",
                filename,
                record.applied_at.format("%Y-%m-%d %H:%M:%S")
            );
        }
    }

    println!("{:-<60}", "");
    println!(
        "Summary: {} pending, {} applied, {} modified",
        pending_count, applied_count, modified_count
    );

    Ok(())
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
