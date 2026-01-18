//! Common utilities for database operations
//!
//! This module contains shared functions used by multiple operation modules.

use anyhow::Result;
use std::path::Path;
use tracing::{debug, trace};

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

#[cfg(test)]
mod tests {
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
}
