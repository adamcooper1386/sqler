//! SQL database management tool
//!
//! This tool provides commands for managing the database lifecycle including
//! creating, dropping, migrating, and seeding the database.

use anyhow::{anyhow, Result};
use clap::Parser;
use tracing_subscriber::EnvFilter;

use sqler::operations::{
    clean_db, create_db, drop_db, migrate, migrate_down, query, query_file, recreate_db, seed,
    set_permissions,
};
use sqler::{log_env_diagnostics, Cli, Commands, MigrateCommand};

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

    // Helper to get database URL (required for most commands)
    let get_db_url = || -> Result<String> {
        cli.database_url
            .clone()
            .ok_or_else(|| anyhow!("DATABASE_URL not set. Use --database-url or set DATABASE_URL environment variable."))
    };

    // Helper to get root database URL (falls back to database URL)
    let get_root_url = || -> Result<String> {
        cli.root_database_url
            .clone()
            .or_else(|| cli.database_url.clone())
            .ok_or_else(|| anyhow!("Neither ROOT_DATABASE_URL nor DATABASE_URL is set. Use --root-database-url, --database-url, or set environment variables."))
    };

    let dry_run = cli.dry_run;
    let verbose = cli.verbose;

    match cli.command {
        Commands::CreateDb => create_db(&get_root_url()?, dry_run, verbose).await?,
        Commands::DropDb => drop_db(&get_root_url()?, dry_run, verbose).await?,
        Commands::RecreateDb => recreate_db(&get_root_url()?, dry_run, verbose).await?,
        Commands::CleanDb => clean_db(&get_db_url()?, dry_run, verbose).await?,
        Commands::Migrate(args) => {
            // Check if this is a "migrate down" subcommand
            if let Some(MigrateCommand::Down { count, to }) = args.command {
                migrate_down(&get_db_url()?, count, to, dry_run, verbose).await?
            } else {
                // Regular migrate (forward)
                migrate(
                    &get_db_url()?,
                    args.pattern,
                    args.force,
                    args.status,
                    args.transaction,
                    dry_run,
                    verbose,
                )
                .await?
            }
        }
        Commands::Seed { filename } => seed(&get_db_url()?, &cli.env, filename, dry_run, verbose).await?,
        Commands::SetPermissions => set_permissions(&get_root_url()?, dry_run, verbose).await?,
        Commands::Query { sql } => query(&get_db_url()?, sql, dry_run, verbose).await?,
        Commands::QueryFile { file } => query_file(&get_db_url()?, file, dry_run, verbose).await?,
    }

    Ok(())
}
