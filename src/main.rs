//! SQL database management tool
//!
//! This tool provides commands for managing the database lifecycle including
//! creating, dropping, migrating, and seeding the database.

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use sqler::operations::{
    clean_db, create_db, drop_db, migrate, query, query_file, recreate_db, seed, set_permissions,
};
use sqler::{log_env_diagnostics, Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Set SQL directory override if provided via CLI or env var
    sqler::file_utils::set_sql_dir_override(cli.sql_dir.clone());

    // Initialize tracing based on verbose flag
    let log_level = if cli.verbose {
        "sql=trace,sqlx=debug"
    } else {
        "sql=debug"
    };

    tracing_subscriber::fmt()
        .without_time()
        .with_target(cli.verbose)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(log_level)),
        )
        .init();

    // Log environment diagnostics in verbose mode
    if cli.verbose {
        log_env_diagnostics();
    }

    match cli.command {
        Commands::CreateDb => create_db().await?,
        Commands::DropDb => drop_db().await?,
        Commands::RecreateDb => recreate_db().await?,
        Commands::CleanDb => clean_db().await?,
        Commands::Migrate {
            filename,
            force,
            status,
        } => migrate(filename, force, status).await?,
        Commands::Seed { filename } => seed(filename).await?,
        Commands::SetPermissions => set_permissions().await?,
        Commands::Query { sql } => query(sql).await?,
        Commands::QueryFile { file } => query_file(file).await?,
    }

    Ok(())
}
