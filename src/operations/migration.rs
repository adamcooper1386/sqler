//! Database migration operations
//!
//! This module handles running database migrations.

use anyhow::Result;
use std::path::PathBuf;
use tracing::{debug, info};

use crate::connection::{get_db_url, new_db_pool};
use crate::file_utils::{find_sql_file_recursive, get_sql_dir, list_sql_files_recursive};
use crate::operations::common::execute_sql_file;

/// Run migrations (all or specific file)
pub async fn migrate(filename: Option<String>) -> Result<()> {
    let sql_dir = get_sql_dir()?;
    let migrations_dir = sql_dir.join("migrations");

    if !migrations_dir.exists() {
        return Err(anyhow::anyhow!(
            "Migrations directory not found: {}",
            migrations_dir.display()
        ));
    }

    let db = match new_db_pool(&get_db_url(), 5).await {
        Ok(pool) => pool,
        Err(e) => {
            crate::connection::log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to database for migrations: {}",
                e
            ));
        }
    };

    let migration_files: Vec<PathBuf> = if let Some(pattern) = filename {
        // Run specific migration (now with recursive search)
        info!("Running specific migration matching pattern: {}", pattern);
        match find_sql_file_recursive(&migrations_dir, &pattern)? {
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
        info!("Running all migrations...");
        list_sql_files_recursive(&migrations_dir, None)?
    };

    if migration_files.is_empty() {
        info!("No migration files found");
        return Ok(());
    }

    info!("Found {} migration file(s) to run", migration_files.len());

    for migration_file in migration_files {
        let file_name = migration_file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        info!("Running migration: {}", file_name);
        execute_sql_file(&db, &migration_file).await?;
        debug!("Successfully completed migration: {}", file_name);
    }

    info!("All migrations completed successfully");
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
        // let result = migrate(None).await;
    }
}
