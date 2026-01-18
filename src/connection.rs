//! Database connection management
//!
//! This module handles database connection configuration and pooling.

use sqlx::{postgres::PgPoolOptions, Pool, Postgres};

pub type Db = Pool<Postgres>;

/// Log diagnostic information about database environment variables
pub fn log_env_diagnostics() {
    tracing::debug!("Database environment variables diagnostic:");

    let db_vars = ["DO_KAPI_DATABASE_URL", "DEV_KAPI_DATABASE_URL"];
    let root_vars = ["DO_DATABASE_URL", "DEV_POSTGRES_URL"];

    tracing::debug!("Application database URLs:");
    for var in &db_vars {
        match std::env::var(var) {
            Ok(val) => tracing::debug!("  {} = {}", var, mask_password(&val)),
            Err(_) => tracing::debug!("  {} = (not set)", var),
        }
    }

    tracing::debug!("Root/admin database URLs:");
    for var in &root_vars {
        match std::env::var(var) {
            Ok(val) => tracing::debug!("  {} = {}", var, mask_password(&val)),
            Err(_) => tracing::debug!("  {} = (not set)", var),
        }
    }

    tracing::debug!("All environment variables starting with 'D':");
    let mut d_vars: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| k.starts_with("D"))
        .collect();
    d_vars.sort_by(|a, b| a.0.cmp(&b.0));

    for (key, value) in d_vars {
        if key.to_uppercase().contains("URL") || key.to_uppercase().contains("DATABASE") {
            tracing::debug!("  {} = {}", key, mask_password(&value));
        } else {
            tracing::debug!("  {} = {}", key, value);
        }
    }
}

/// Get the application database URL from environment variables
/// Prefers DO_KAPI_DATABASE_URL (production) over DEV_KAPI_DATABASE_URL (development)
pub fn get_db_url() -> String {
    tracing::debug!("Looking for application database URL...");

    if let Ok(url) = std::env::var("DO_KAPI_DATABASE_URL") {
        tracing::debug!("Using production database URL from DO_KAPI_DATABASE_URL");
        tracing::trace!("Database URL: {}", mask_password(&url));
        url
    } else if let Ok(url) = std::env::var("DEV_KAPI_DATABASE_URL") {
        tracing::debug!("Using development database URL from DEV_KAPI_DATABASE_URL");
        tracing::trace!("Database URL: {}", mask_password(&url));
        url
    } else {
        tracing::error!("Neither DO_KAPI_DATABASE_URL nor DEV_KAPI_DATABASE_URL is set");
        tracing::debug!(
            "Available environment variables starting with 'D': {:?}",
            std::env::vars()
                .filter(|(k, _)| k.starts_with("D"))
                .map(|(k, _)| k)
                .collect::<Vec<_>>()
        );
        panic!("Neither DO_KAPI_DATABASE_URL nor DEV_KAPI_DATABASE_URL is set")
    }
}

/// Get the root database URL for administrative operations (create/drop database)
/// Prefers DO_DATABASE_URL (production) over DEV_POSTGRES_URL (development)
pub fn get_root_db_url() -> String {
    tracing::debug!("Looking for root database URL...");

    if let Ok(url) = std::env::var("DO_DATABASE_URL") {
        tracing::debug!("Using production root URL from DO_DATABASE_URL");
        tracing::trace!("Root URL: {}", mask_password(&url));
        url
    } else if let Ok(url) = std::env::var("DEV_POSTGRES_URL") {
        tracing::debug!("Using development root URL from DEV_POSTGRES_URL");
        tracing::trace!("Root URL: {}", mask_password(&url));
        url
    } else {
        tracing::error!("Neither DO_DATABASE_URL nor DEV_POSTGRES_URL is set");
        tracing::debug!(
            "Available environment variables starting with 'D': {:?}",
            std::env::vars()
                .filter(|(k, _)| k.starts_with("D"))
                .map(|(k, _)| k)
                .collect::<Vec<_>>()
        );
        panic!("Neither DO_DATABASE_URL nor DEV_POSTGRES_URL is set")
    }
}

/// Create a new database connection pool with the specified max connections
pub async fn new_db_pool(db_con_url: &str, max_connections: u32) -> Result<Db, sqlx::Error> {
    tracing::debug!(
        "Creating database connection pool with {} max connections",
        max_connections
    );
    tracing::trace!("Connecting to database: {}", mask_password(db_con_url));

    match PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(db_con_url)
        .await
    {
        Ok(pool) => {
            tracing::debug!("Successfully created database connection pool");
            Ok(pool)
        }
        Err(e) => {
            tracing::error!("Failed to create database connection pool: {}", e);
            tracing::debug!("Connection URL was: {}", mask_password(db_con_url));
            Err(e)
        }
    }
}

/// Mask passwords in database URLs for safe logging
pub fn mask_password_public(url: &str) -> String {
    mask_password(url)
}

/// Mask passwords in database URLs for safe logging
fn mask_password(url: &str) -> String {
    if let Some(at_pos) = url.find('@') {
        if let Some(colon_pos) = url[..at_pos].rfind(':') {
            let mut masked = url.to_string();
            masked.replace_range(colon_pos + 1..at_pos, "****");
            return masked;
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    #[serial]
    fn test_get_db_url_with_do_url() {
        std::env::set_var("DO_KAPI_DATABASE_URL", "postgres://prod");
        std::env::set_var("DEV_KAPI_DATABASE_URL", "postgres://dev");

        assert_eq!(get_db_url(), "postgres://prod");

        std::env::remove_var("DO_KAPI_DATABASE_URL");
        std::env::remove_var("DEV_KAPI_DATABASE_URL");
    }

    #[test]
    #[serial]
    fn test_get_db_url_with_dev_url_only() {
        std::env::remove_var("DO_KAPI_DATABASE_URL");
        std::env::set_var("DEV_KAPI_DATABASE_URL", "postgres://dev");

        assert_eq!(get_db_url(), "postgres://dev");

        std::env::remove_var("DEV_KAPI_DATABASE_URL");
    }

    #[test]
    #[serial]
    #[should_panic(expected = "Neither DO_KAPI_DATABASE_URL nor DEV_KAPI_DATABASE_URL")]
    fn test_get_db_url_missing_both() {
        std::env::remove_var("DO_KAPI_DATABASE_URL");
        std::env::remove_var("DEV_KAPI_DATABASE_URL");
        get_db_url();
    }

    #[test]
    #[serial]
    fn test_get_root_db_url_with_do_url() {
        std::env::set_var("DO_DATABASE_URL", "postgres://prod_root");
        std::env::set_var("DEV_POSTGRES_URL", "postgres://dev_root");

        assert_eq!(get_root_db_url(), "postgres://prod_root");

        std::env::remove_var("DO_DATABASE_URL");
        std::env::remove_var("DEV_POSTGRES_URL");
    }

    #[test]
    #[serial]
    fn test_get_root_db_url_with_dev_url_only() {
        std::env::remove_var("DO_DATABASE_URL");
        std::env::set_var("DEV_POSTGRES_URL", "postgres://dev_root");

        assert_eq!(get_root_db_url(), "postgres://dev_root");

        std::env::remove_var("DEV_POSTGRES_URL");
    }

    #[test]
    #[serial]
    #[should_panic(expected = "Neither DO_DATABASE_URL nor DEV_POSTGRES_URL")]
    fn test_get_root_db_url_missing_both() {
        std::env::remove_var("DO_DATABASE_URL");
        std::env::remove_var("DEV_POSTGRES_URL");
        get_root_db_url();
    }
}
