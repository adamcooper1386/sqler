//! Command-line interface definitions
//!
//! This module defines the CLI structure and commands for the SQL tool.

use clap::{Args, Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "sqler")]
#[command(author, version, about, long_about = None)]
#[command(after_help = "\
EXIT CODES:
    0  Success
    1  Execution error (SQL syntax, constraint violation, configuration)
    2  Connection error (network, authentication - may be retryable)
    3  Lock contention (another migration is running)
    4  Migration drift (modified migration, or --check found pending/modified/missing migrations)
    5  Timeout exceeded
")]
pub struct Cli {
    /// Database URL for app operations
    #[arg(long, global = true, env = "DATABASE_URL")]
    pub database_url: Option<String>,

    /// Root database URL for admin operations (create-db, drop-db, set-permissions).
    /// Falls back to --database-url if not specified.
    #[arg(long, global = true, env = "ROOT_DATABASE_URL")]
    pub root_database_url: Option<String>,

    /// Environment for seed filtering: dev, prod, staging, etc.
    #[arg(long, global = true, env = "SQLER_ENV", default_value = "dev")]
    pub env: String,

    /// Path to SQL files directory
    #[arg(long, global = true, env = "SQLER_DIR")]
    pub sql_dir: Option<PathBuf>,

    /// Enable verbose logging
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Preview operations without executing (shows files; with --verbose shows SQL statements)
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Output results as JSON (for CI/CD integration)
    #[arg(long, global = true)]
    pub json: bool,

    /// Overall command timeout in seconds
    #[arg(long, global = true, value_name = "SECONDS")]
    pub timeout: Option<u64>,

    /// Database connection timeout in seconds (default: 30)
    #[arg(long, global = true, value_name = "SECONDS")]
    pub connect_timeout: Option<u64>,

    /// Per-statement timeout in seconds (for long-running DDL)
    #[arg(long, global = true, value_name = "SECONDS")]
    pub statement_timeout: Option<u64>,

    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// Parse arguments and enforce conflicts that span a parent global argument
    /// and a nested subcommand argument regardless of their command-line order.
    pub fn try_parse_from<I, T>(itr: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let cli = <Self as Parser>::try_parse_from(itr)?;
        if cli.dry_run
            && matches!(
                &cli.command,
                Commands::Migrate(MigrateArgs { check: true, .. })
            )
        {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                "the argument '--dry-run' cannot be used with '--check'",
            ));
        }
        Ok(cli)
    }

    /// Parse process arguments, printing clap errors and exiting on failure.
    pub fn parse() -> Self {
        Self::try_parse_from(std::env::args_os()).unwrap_or_else(|error| error.exit())
    }
}

#[derive(Subcommand)]
pub enum Commands {
    /// Create the database and user
    #[command(name = "create-db")]
    CreateDb,

    /// Drop the database and user
    #[command(name = "drop-db")]
    DropDb,

    /// Drop and recreate the database
    #[command(name = "recreate-db")]
    RecreateDb,

    /// Clean the database (drop all tables/types/sequences but keep database and user)
    #[command(name = "clean-db")]
    CleanDb,

    /// Run pending migrations from sql/migrations/
    ///
    /// Migrations are tracked in the `_sqler_migrations` table. Each migration is
    /// recorded with its filename and SHA-256 checksum. Already-applied migrations
    /// are skipped, making this command safe to run multiple times (idempotent).
    ///
    /// If a migration file has changed since it was applied, a warning is shown.
    /// Use --force with a pattern to re-run a specific migration.
    #[command(long_about = "Run pending migrations from sql/migrations/\n\n\
        Migrations are tracked in the `_sqler_migrations` table. Each migration is \
        recorded with its filename and SHA-256 checksum. Already-applied migrations \
        are skipped, making this command safe to run multiple times (idempotent).\n\n\
        If a migration file has changed since it was applied, a warning is shown. \
        Use --force with a pattern to re-run a specific migration.\n\n\
        Use --check to verify that migration files and the tracking ledger match \
        exactly without modifying the database.\n\n\
        Use 'migrate down' to roll back migrations.")]
    Migrate(MigrateArgs),

    /// Run seed scripts (all or specific file)
    Seed {
        /// Optional seed file name or pattern (e.g., "02" or "02-generic-foods")
        /// If not specified, runs all seed files
        filename: Option<String>,
    },

    /// Execute a raw SQL query (be careful!)
    Query {
        /// SQL query to execute
        sql: String,
    },

    /// Execute SQL from a file (be careful!)
    #[command(name = "query-file")]
    QueryFile {
        /// Path to SQL file to execute
        file: String,
    },

    /// Set database permissions (grants and ownership)
    #[command(name = "set-permissions")]
    SetPermissions,
}

/// Arguments for the migrate command
#[derive(Args)]
pub struct MigrateArgs {
    /// Migration file name or pattern (e.g., "01" or "01-create-schema")
    #[arg(value_name = "PATTERN")]
    pub pattern: Option<String>,

    /// Re-run a migration even if already applied (updates checksum). Requires a pattern
    #[arg(long, short = 'f')]
    pub force: bool,

    /// Show migration status (pending/applied/modified) without running
    #[arg(long)]
    pub status: bool,

    /// Wrap all migrations in a single transaction (all-or-nothing)
    #[arg(long, short = 't')]
    pub transaction: bool,

    /// Verify migration state without executing migrations or creating the tracking table
    #[arg(
        long,
        conflicts_with_all = ["pattern", "force", "status", "transaction", "dry_run"]
    )]
    pub check: bool,

    /// Skip advisory locking (use if locking causes issues in your environment)
    #[arg(long)]
    pub no_lock: bool,

    /// Timeout for acquiring migration lock in seconds (default: 30)
    #[arg(long, value_name = "SECONDS")]
    pub lock_timeout: Option<u64>,

    #[command(subcommand)]
    pub command: Option<MigrateCommand>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_check_conflicts_with_incompatible_arguments() {
        for args in [
            vec!["sqler", "migrate", "--check", "01"],
            vec!["sqler", "migrate", "--check", "--force"],
            vec!["sqler", "migrate", "--check", "--status"],
            vec!["sqler", "migrate", "--check", "--transaction"],
            vec!["sqler", "--dry-run", "migrate", "--check"],
        ] {
            assert!(
                Cli::try_parse_from(&args).is_err(),
                "expected arguments to conflict: {args:?}"
            );
        }
    }

    #[test]
    fn migrate_check_parses_in_human_and_json_modes() {
        for args in [
            vec!["sqler", "migrate", "--check"],
            vec!["sqler", "--json", "migrate", "--check"],
        ] {
            let cli = Cli::try_parse_from(&args).expect("migrate --check should parse");
            let Commands::Migrate(migrate) = cli.command else {
                panic!("expected migrate command");
            };
            assert!(migrate.check);
        }
    }
}

/// Subcommands for migration operations
#[derive(Subcommand)]
pub enum MigrateCommand {
    /// Roll back applied migrations
    ///
    /// Runs the corresponding .down.sql file for each migration being rolled back.
    /// Migrations are rolled back in reverse order of application (most recent first).
    #[command(long_about = "Roll back applied migrations\n\n\
        Runs the corresponding .down.sql file for each migration being rolled back. \
        Migrations are rolled back in reverse order of application (most recent first).\n\n\
        Examples:\n  \
        sqler migrate down       # Roll back 1 migration\n  \
        sqler migrate down 3     # Roll back 3 migrations\n  \
        sqler migrate down --to 02  # Roll back to migration 02 (exclusive)")]
    Down {
        /// Number of migrations to roll back (default: 1)
        #[arg(value_name = "COUNT")]
        count: Option<usize>,

        /// Roll back to this migration (exclusive - this migration stays applied)
        #[arg(long, value_name = "PATTERN", conflicts_with = "count")]
        to: Option<String>,
    },
}
