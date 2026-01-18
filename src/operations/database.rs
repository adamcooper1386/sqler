//! Database lifecycle operations
//!
//! This module handles creating, dropping, and recreating the database.

use anyhow::Result;
use sqlx::Row;
use tracing::info;

use crate::connection::{log_env_diagnostics, new_db_pool};
use crate::file_utils::get_sql_dir;
use crate::operations::common::{execute_sql_file, preview_sql_file};

const SQL_CREATE_DB_FILE_NAME: &str = "00-create-db.sql";
const SQL_DROP_DB_FILE_NAME: &str = "00-drop-db.sql";
const SQL_DROP_ALL_FILE_NAME: &str = "00-drop-all.sql";

/// Create the database and user
pub async fn create_db(root_db_url: &str, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would create database and user...");
    } else {
        info!("Creating database and user...");
    }

    let sql_dir = get_sql_dir()?;
    let sql_create_db_file = sql_dir.join(SQL_CREATE_DB_FILE_NAME);
    tracing::debug!("Looking for SQL file: {}", sql_create_db_file.display());

    if !sql_create_db_file.exists() {
        return Err(anyhow::anyhow!(
            "Database creation script not found: {}",
            sql_create_db_file.display()
        ));
    }

    if dry_run {
        preview_sql_file(&sql_create_db_file, verbose)?;
        return Ok(());
    }

    tracing::debug!("Getting root database connection for creation...");
    let root_db = match new_db_pool(root_db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to root database for creation: {}",
                e
            ));
        }
    };
    execute_sql_file(&root_db, &sql_create_db_file).await?;

    info!("Database and user created successfully");
    Ok(())
}

/// Drop the database and user
pub async fn drop_db(root_db_url: &str, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would drop database and user...");
    } else {
        info!("Dropping database and user...");
    }

    let sql_dir = get_sql_dir()?;
    let sql_drop_db_file = sql_dir.join(SQL_DROP_DB_FILE_NAME);
    tracing::debug!("Looking for SQL file: {}", sql_drop_db_file.display());

    if !sql_drop_db_file.exists() {
        return Err(anyhow::anyhow!(
            "Database drop script not found: {}",
            sql_drop_db_file.display()
        ));
    }

    if dry_run {
        preview_sql_file(&sql_drop_db_file, verbose)?;
        return Ok(());
    }

    tracing::debug!("Getting root database connection for dropping...");
    let root_db = match new_db_pool(root_db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to root database for dropping: {}",
                e
            ));
        }
    };
    execute_sql_file(&root_db, &sql_drop_db_file).await?;

    info!("Database and user dropped successfully");
    Ok(())
}

/// Drop and recreate the database
pub async fn recreate_db(root_db_url: &str, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would recreate database...");
    } else {
        info!("Recreating database...");
    }

    // First drop (ignore errors if database doesn't exist)
    let _ = drop_db(root_db_url, dry_run, verbose).await;

    // Then create
    create_db(root_db_url, dry_run, verbose).await?;

    if !dry_run {
        info!("Database recreated successfully");
    }
    Ok(())
}

/// Clean the database (drop all tables/types/sequences but keep database and user)
pub async fn clean_db(db_url: &str, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would clean database (drop all tables/types/sequences)...");
    } else {
        info!("Cleaning database (dropping all tables/types/sequences)...");
    }

    let sql_dir = get_sql_dir()?;
    let sql_drop_all_file = sql_dir.join(SQL_DROP_ALL_FILE_NAME);
    tracing::debug!("Looking for SQL file: {}", sql_drop_all_file.display());

    if !sql_drop_all_file.exists() {
        return Err(anyhow::anyhow!(
            "Database clean script not found: {}",
            sql_drop_all_file.display()
        ));
    }

    if dry_run {
        preview_sql_file(&sql_drop_all_file, verbose)?;
        return Ok(());
    }

    tracing::debug!("Getting application database connection for clean operation...");
    tracing::info!(
        "Connecting to database for clean operation: {}",
        crate::connection::mask_password_public(db_url)
    );

    // Extract user and database info from URL for debugging
    if let Ok(parsed) = url::Url::parse(db_url) {
        tracing::info!(
            "Connection details - User: {:?}, Host: {:?}, Database: {:?}",
            parsed.username(),
            parsed.host_str(),
            parsed.path().trim_start_matches('/')
        );
    }

    let app_db = match new_db_pool(db_url, 5).await {
        Ok(pool) => {
            // Query the database to show actual connected user and database
            match sqlx::query("SELECT current_user, current_database()")
                .fetch_one(&pool)
                .await
            {
                Ok(row) => {
                    let current_user: String = row.get(0);
                    let current_db: String = row.get(1);
                    tracing::info!(
                        "Successfully connected as user '{}' to database '{}'",
                        current_user,
                        current_db
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        "Connected successfully but failed to query current user/database: {}",
                        e
                    );
                }
            }
            pool
        }
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to application database for clean operation: {}",
                e
            ));
        }
    };
    execute_sql_file(&app_db, &sql_drop_all_file).await?;

    info!("Database cleaned successfully (all tables/types/sequences dropped)");
    Ok(())
}

/// Set database permissions (grants and ownership)
pub async fn set_permissions(root_db_url: &str, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would set database permissions...");
    } else {
        info!("Setting database permissions...");
    }

    let sql_dir = get_sql_dir()?;
    let permissions_file = sql_dir.join("permissions.sql");

    if !permissions_file.exists() {
        return Err(anyhow::anyhow!(
            "Permissions script not found: {}",
            permissions_file.display()
        ));
    }

    if dry_run {
        preview_sql_file(&permissions_file, verbose)?;
        return Ok(());
    }

    let root_db = match new_db_pool(root_db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to root database for permissions: {}",
                e
            ));
        }
    };
    execute_sql_file(&root_db, &permissions_file).await?;

    info!("Database permissions set successfully");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Note: These tests would require a test database setup
    // For now, we just test that the functions compile and can be called

    #[test]
    fn test_file_constants() {
        assert_eq!(SQL_CREATE_DB_FILE_NAME, "00-create-db.sql");
        assert_eq!(SQL_DROP_DB_FILE_NAME, "00-drop-db.sql");
    }
}
