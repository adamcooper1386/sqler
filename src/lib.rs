//! SQL database management tool library
//!
//! This library provides modular components for database operations including
//! migrations, seeding, and direct query execution.

pub mod cli;
pub mod connection;
pub mod error;
pub mod file_utils;
pub mod operations;
pub mod output;
pub mod parser;

// Re-export commonly used types and functions
pub use cli::{Cli, Commands, MigrateCommand};
pub use connection::{log_env_diagnostics, new_db_pool, new_db_pool_with_options, Db};
pub use error::SqlerError;
pub use output::JsonOutput;
pub use parser::split_sql_statements;
