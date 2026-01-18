//! Database connection management
//!
//! This module handles database connection configuration and pooling.

use std::time::Duration;

use sqlx::{postgres::PgPoolOptions, Pool, Postgres};

use crate::error::SqlerError;

pub type Db = Pool<Postgres>;

/// Default connection timeout in seconds
pub const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 30;

/// Log diagnostic information about database environment variables
pub fn log_env_diagnostics() {
    tracing::debug!("Database environment variables diagnostic:");

    let vars = ["DATABASE_URL", "ROOT_DATABASE_URL", "SQLER_ENV", "SQLER_DIR"];

    for var in &vars {
        match std::env::var(var) {
            Ok(val) => {
                if var.contains("URL") {
                    tracing::debug!("  {} = {}", var, mask_password(&val));
                } else {
                    tracing::debug!("  {} = {}", var, val);
                }
            }
            Err(_) => tracing::debug!("  {} = (not set)", var),
        }
    }
}

/// Create a new database connection pool with the specified max connections
///
/// This is the legacy function for backwards compatibility.
/// Prefer `new_db_pool_with_options` for new code.
pub async fn new_db_pool(db_con_url: &str, max_connections: u32) -> Result<Db, sqlx::Error> {
    new_db_pool_with_options(db_con_url, max_connections, None, None)
        .await
        .map_err(|e| sqlx::Error::Configuration(e.to_string().into()))
}

/// Create a new database connection pool with configurable timeouts
///
/// # Arguments
/// * `db_con_url` - Database connection URL
/// * `max_connections` - Maximum number of connections in the pool
/// * `connect_timeout` - Optional connection timeout (defaults to 30 seconds)
/// * `statement_timeout` - Optional per-statement timeout (set via SET statement_timeout)
pub async fn new_db_pool_with_options(
    db_con_url: &str,
    max_connections: u32,
    connect_timeout: Option<Duration>,
    statement_timeout: Option<Duration>,
) -> Result<Db, SqlerError> {
    let timeout = connect_timeout.unwrap_or(Duration::from_secs(DEFAULT_CONNECT_TIMEOUT_SECS));

    tracing::debug!(
        "Creating database connection pool with {} max connections, {}s connect timeout",
        max_connections,
        timeout.as_secs()
    );
    tracing::trace!("Connecting to database: {}", mask_password(db_con_url));

    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(timeout)
        .connect(db_con_url)
        .await
        .map_err(|e| {
            tracing::error!("Failed to create database connection pool: {}", e);
            tracing::debug!("Connection URL was: {}", mask_password(db_con_url));
            SqlerError::connection_with_source(
                format!("Failed to connect to database: {}", e),
                e.into(),
            )
        })?;

    tracing::debug!("Successfully created database connection pool");

    // Set statement timeout if specified
    if let Some(stmt_timeout) = statement_timeout {
        let timeout_ms = stmt_timeout.as_millis();
        tracing::debug!("Setting statement timeout to {}ms", timeout_ms);

        sqlx::query(&format!("SET statement_timeout = {}", timeout_ms))
            .execute(&pool)
            .await
            .map_err(|e| {
                SqlerError::execution_with_source(
                    format!("Failed to set statement timeout: {}", e),
                    e.into(),
                )
            })?;
    }

    Ok(pool)
}

/// Mask passwords in database URLs for safe logging
pub fn mask_password_public(url: &str) -> String {
    mask_password(url)
}

/// Mask passwords in database URLs for safe logging
/// Handles URLs like: postgres://user:password@host:port/db
/// Also handles passwords containing @ symbols by finding the last @ as the host delimiter
fn mask_password(url: &str) -> String {
    // Find the scheme separator (://)
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let after_scheme = scheme_end + 3;

    // Find the last @ which separates credentials from host
    let Some(at_pos) = url.rfind('@') else {
        return url.to_string();
    };

    // The @ must be after the scheme
    if at_pos <= after_scheme {
        return url.to_string();
    }

    // Look for the colon separating user from password (after scheme, before @)
    let credentials = &url[after_scheme..at_pos];
    let Some(colon_pos) = credentials.find(':') else {
        // No password in URL (just user@host)
        return url.to_string();
    };

    // Build masked URL: scheme + user + :****@ + rest
    let absolute_colon = after_scheme + colon_pos;
    let mut masked = url.to_string();
    masked.replace_range(absolute_colon + 1..at_pos, "****");
    masked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_password_standard_url() {
        let url = "postgres://user:secretpassword@localhost:5432/mydb";
        let masked = mask_password(url);
        assert_eq!(masked, "postgres://user:****@localhost:5432/mydb");
    }

    #[test]
    fn test_mask_password_complex_password() {
        // Password with special characters
        let url = "postgres://admin:p@ss:word!@db.example.com:5432/production";
        let masked = mask_password(url);
        assert_eq!(masked, "postgres://admin:****@db.example.com:5432/production");
    }

    #[test]
    fn test_mask_password_no_password() {
        // URL without password (just user)
        let url = "postgres://user@localhost:5432/mydb";
        let masked = mask_password(url);
        // No colon before @, so nothing to mask
        assert_eq!(masked, "postgres://user@localhost:5432/mydb");
    }

    #[test]
    fn test_mask_password_no_credentials() {
        // URL without any credentials
        let url = "postgres://localhost:5432/mydb";
        let masked = mask_password(url);
        assert_eq!(masked, "postgres://localhost:5432/mydb");
    }

    #[test]
    fn test_mask_password_empty_password() {
        let url = "postgres://user:@localhost:5432/mydb";
        let masked = mask_password(url);
        assert_eq!(masked, "postgres://user:****@localhost:5432/mydb");
    }

    #[test]
    fn test_mask_password_public_wrapper() {
        // Test that the public wrapper works the same as private function
        let url = "postgres://user:secret@localhost/db";
        assert_eq!(mask_password_public(url), mask_password(url));
    }
}
