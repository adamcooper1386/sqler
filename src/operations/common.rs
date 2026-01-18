//! Common utilities for database operations
//!
//! This module contains shared functions used by multiple operation modules.

use anyhow::Result;
use sqlx::Acquire;
use std::path::Path;
use tracing::{debug, info, trace};

use crate::connection::Db;
use crate::parser::split_sql_statements;

/// Execute a SQL file by splitting it into statements and running them sequentially
pub async fn execute_sql_file(db: &Db, file: &Path) -> Result<()> {
    debug!("Executing SQL file: {}", file.display());

    let content = std::fs::read_to_string(file)?;
    let statements = split_sql_statements(&content);

    debug!("Found {} SQL statements in file", statements.len());

    for (i, statement) in statements.iter().enumerate() {
        trace!(
            "Executing statement {}/{}: {}",
            i + 1,
            statements.len(),
            if statement.len() > 100 {
                format!("{}...", &statement[..100])
            } else {
                statement.clone()
            }
        );

        if let Err(e) = sqlx::query(statement).execute(db).await {
            // Log connection diagnostics on SQL execution error
            crate::connection::log_env_diagnostics();

            return Err(anyhow::anyhow!(
                "Failed to execute statement {} in {}: {}\n\
                Statement was: {}\n\
                Error details: {}",
                i + 1,
                file.display(),
                e,
                if statement.len() > 200 {
                    format!("{}...", &statement[..200])
                } else {
                    statement.clone()
                },
                e
            ));
        }
    }

    debug!(
        "Successfully executed all statements from {}",
        file.display()
    );
    Ok(())
}

/// Execute a SQL file within an existing transaction
pub async fn execute_sql_file_in_transaction<'c>(
    tx: &mut sqlx::Transaction<'c, sqlx::Postgres>,
    file: &Path,
) -> Result<()> {
    debug!("Executing SQL file in transaction: {}", file.display());

    let content = std::fs::read_to_string(file)?;
    let statements = split_sql_statements(&content);

    debug!("Found {} SQL statements in file", statements.len());

    for (i, statement) in statements.iter().enumerate() {
        trace!(
            "Executing statement {}/{}: {}",
            i + 1,
            statements.len(),
            if statement.len() > 100 {
                format!("{}...", &statement[..100])
            } else {
                statement.clone()
            }
        );

        let conn = tx.acquire().await?;
        if let Err(e) = sqlx::query(statement).execute(&mut *conn).await {
            return Err(anyhow::anyhow!(
                "Failed to execute statement {} in {}: {}\n\
                Statement was: {}\n\
                Error details: {}",
                i + 1,
                file.display(),
                e,
                if statement.len() > 200 {
                    format!("{}...", &statement[..200])
                } else {
                    statement.clone()
                },
                e
            ));
        }
    }

    debug!(
        "Successfully executed all statements from {} (in transaction)",
        file.display()
    );
    Ok(())
}

/// Preview a SQL file without executing (for dry-run mode)
///
/// In normal mode, shows the file path and statement count.
/// In verbose mode, also prints each SQL statement that would be executed.
pub fn preview_sql_file(file: &Path, verbose: bool) -> Result<()> {
    let content = std::fs::read_to_string(file)?;
    let statements = split_sql_statements(&content);

    info!(
        "[DRY-RUN] Would execute: {} ({} statement{})",
        file.display(),
        statements.len(),
        if statements.len() == 1 { "" } else { "s" }
    );

    if verbose {
        for (i, statement) in statements.iter().enumerate() {
            // Print the full statement with clear delimiters
            println!("  -- Statement {}/{}:", i + 1, statements.len());
            for line in statement.lines() {
                println!("  {}", line);
            }
            println!();
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_execute_sql_file_splits_statements() {
        // This would need a mock database to test properly
        // For now, we just test that the function compiles

        let temp_file = NamedTempFile::new().unwrap();
        writeln!(temp_file.as_file(), "SELECT 1; SELECT 2;").unwrap();

        // Would need async test with mock DB
        // let result = execute_sql_file(&mock_db, temp_file.path()).await;
    }

    #[test]
    fn test_preview_sql_file_basic() {
        let temp_file = NamedTempFile::new().unwrap();
        writeln!(temp_file.as_file(), "SELECT 1;").unwrap();

        // Should succeed without verbose mode
        let result = preview_sql_file(temp_file.path(), false);
        assert!(result.is_ok());
    }

    #[test]
    fn test_preview_sql_file_verbose() {
        let temp_file = NamedTempFile::new().unwrap();
        writeln!(temp_file.as_file(), "SELECT 1; SELECT 2;").unwrap();

        // Should succeed with verbose mode
        let result = preview_sql_file(temp_file.path(), true);
        assert!(result.is_ok());
    }

    #[test]
    fn test_preview_sql_file_nonexistent() {
        let result = preview_sql_file(std::path::Path::new("/nonexistent/file.sql"), false);
        assert!(result.is_err());
    }
}
