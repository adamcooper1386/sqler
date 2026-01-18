//! Direct SQL query execution
//!
//! This module handles executing raw SQL queries against the database.

use anyhow::Result;
use sqlx::Row;
use std::fs;
use tracing::{debug, info, warn};

use crate::connection::{log_env_diagnostics, new_db_pool};
use crate::parser::split_sql_statements;

/// Execute a raw SQL query
pub async fn query(db_url: &str, sql: String, dry_run: bool, verbose: bool) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would execute raw SQL query");
    } else {
        warn!("Executing raw SQL query - be careful!");
    }

    // Split the SQL into statements
    let statements = split_sql_statements(&sql);

    if statements.is_empty() {
        info!("No valid SQL statements to execute");
        return Ok(());
    }

    if dry_run {
        info!(
            "[DRY-RUN] Would execute {} SQL statement{}",
            statements.len(),
            if statements.len() == 1 { "" } else { "s" }
        );

        if verbose {
            for (i, statement) in statements.iter().enumerate() {
                println!("  -- Statement {}/{}:", i + 1, statements.len());
                for line in statement.lines() {
                    println!("  {}", line);
                }
                println!();
            }
        }

        return Ok(());
    }

    let db = match new_db_pool(db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to database for query execution: {}",
                e
            ));
        }
    };

    info!("Executing {} SQL statement(s)", statements.len());

    for (i, statement) in statements.iter().enumerate() {
        debug!("Executing statement {}/{}", i + 1, statements.len());

        // Determine if this is a SELECT query
        let trimmed = statement.trim().to_uppercase();
        let is_select = trimmed.starts_with("SELECT")
            || trimmed.starts_with("WITH")
            || trimmed.starts_with("TABLE")
            || trimmed.starts_with("VALUES");

        if is_select {
            // Execute as query and display results
            let rows = match sqlx::query(statement).fetch_all(&db).await {
                Ok(rows) => rows,
                Err(e) => {
                    crate::connection::log_env_diagnostics();
                    return Err(anyhow::anyhow!(
                        "Failed to execute SELECT query {}/{}: {}\n\
                        Query was: {}",
                        i + 1,
                        statements.len(),
                        e,
                        if statement.len() > 200 {
                            format!("{}...", &statement[..200])
                        } else {
                            statement.clone()
                        }
                    ));
                }
            };

            info!("Query returned {} row(s)", rows.len());

            // Display results (simplified - in real app might want better formatting)
            for (row_idx, row) in rows.iter().enumerate() {
                let mut values = Vec::new();
                for col_idx in 0..row.len() {
                    // Try to get as string, fallback to debug format
                    let value = if let Ok(val) = row.try_get::<String, _>(col_idx) {
                        val
                    } else if let Ok(val) = row.try_get::<i32, _>(col_idx) {
                        val.to_string()
                    } else if let Ok(val) = row.try_get::<i64, _>(col_idx) {
                        val.to_string()
                    } else if let Ok(val) = row.try_get::<bool, _>(col_idx) {
                        val.to_string()
                    } else {
                        "?".to_string()
                    };
                    values.push(value);
                }
                println!("Row {}: {}", row_idx + 1, values.join(" | "));
            }
        } else {
            // Execute as command (INSERT, UPDATE, DELETE, etc.)
            let result = match sqlx::query(statement).execute(&db).await {
                Ok(result) => result,
                Err(e) => {
                    crate::connection::log_env_diagnostics();
                    return Err(anyhow::anyhow!(
                        "Failed to execute command {}/{}: {}\n\
                        Statement was: {}",
                        i + 1,
                        statements.len(),
                        e,
                        if statement.len() > 200 {
                            format!("{}...", &statement[..200])
                        } else {
                            statement.clone()
                        }
                    ));
                }
            };

            let rows_affected = result.rows_affected();
            info!(
                "Statement executed successfully, {} row(s) affected",
                rows_affected
            );
        }
    }

    info!("All statements executed successfully");
    Ok(())
}

/// Execute SQL from a file
pub async fn query_file(
    db_url: &str,
    file_path: String,
    dry_run: bool,
    verbose: bool,
) -> Result<()> {
    if dry_run {
        info!("[DRY-RUN] Would execute SQL from file: {}", file_path);
    } else {
        warn!("Executing SQL from file: {} - be careful!", file_path);
    }

    // Read the file
    let sql = fs::read_to_string(&file_path)
        .map_err(|e| anyhow::anyhow!("Failed to read file {}: {}", file_path, e))?;

    info!("Read {} bytes from {}", sql.len(), file_path);

    // Delegate to the query function
    query(db_url, sql, dry_run, verbose).await
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_detect_select_queries() {
        // Test query detection logic
        let select_queries = vec![
            "SELECT * FROM users",
            "select id from items",
            "  SELECT name FROM products  ",
            "WITH cte AS (SELECT 1) SELECT * FROM cte",
            "TABLE users",
            "VALUES (1, 'test')",
        ];

        for sql in select_queries {
            let trimmed = sql.trim().to_uppercase();
            let is_select = trimmed.starts_with("SELECT")
                || trimmed.starts_with("WITH")
                || trimmed.starts_with("TABLE")
                || trimmed.starts_with("VALUES");
            assert!(is_select, "Should detect as SELECT: {}", sql);
        }

        let non_select_queries = vec![
            "INSERT INTO users VALUES (1)",
            "UPDATE users SET name = 'test'",
            "DELETE FROM users",
            "CREATE TABLE test (id INT)",
            "DROP TABLE test",
        ];

        for sql in non_select_queries {
            let trimmed = sql.trim().to_uppercase();
            let is_select = trimmed.starts_with("SELECT")
                || trimmed.starts_with("WITH")
                || trimmed.starts_with("TABLE")
                || trimmed.starts_with("VALUES");
            assert!(!is_select, "Should NOT detect as SELECT: {}", sql);
        }
    }
}
