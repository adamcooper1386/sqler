//! SQL database management tool
//!
//! This tool provides commands for managing the database lifecycle including
//! creating, dropping, migrating, and seeding the database.

use std::time::{Duration, Instant};

use tracing_subscriber::EnvFilter;

use sqler::error::{exit_codes, SqlerError};
use sqler::operations::{
    clean_db, create_db, drop_db, migrate, migrate_check, migrate_down, query, query_file,
    recreate_db, seed, set_permissions, CheckReport,
};
use sqler::output::{
    ErrorInfo, JsonOutput, MigrationState, Status, SummaryInfo, TimingInfo,
};
use sqler::{log_env_diagnostics, Cli, Commands, MigrateCommand};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let start = Instant::now();
    let json_output = cli.json;

    // Set SQL directory override if provided via CLI or env var
    sqler::file_utils::set_sql_dir_override(cli.sql_dir.clone());

    // Initialize tracing based on verbose and json flags
    init_tracing(&cli);

    // Log environment diagnostics in verbose mode (not in JSON mode)
    if cli.verbose && !cli.json {
        log_env_diagnostics();
    }

    // Run the command with optional overall timeout
    let result = run_with_timeout(&cli).await;
    let duration = start.elapsed();

    // Handle output and exit
    handle_result(result, json_output, duration);
}

/// Initialize tracing/logging based on CLI options
fn init_tracing(cli: &Cli) {
    let log_level = if cli.verbose {
        "sql=trace,sqlx=debug"
    } else {
        "sql=debug"
    };

    // When JSON output is enabled, only log errors to stderr
    if cli.json {
        tracing_subscriber::fmt()
            .without_time()
            .with_writer(std::io::stderr)
            .with_max_level(tracing::Level::ERROR)
            .init();
    } else {
        tracing_subscriber::fmt()
            .without_time()
            .with_target(cli.verbose)
            .with_env_filter(
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(log_level)),
            )
            .init();
    }
}

/// Run the command with optional overall timeout
async fn run_with_timeout(cli: &Cli) -> Result<CommandOutcome, SqlerError> {
    if let Some(timeout_secs) = cli.timeout {
        let timeout = Duration::from_secs(timeout_secs);
        match tokio::time::timeout(timeout, run_command(cli)).await {
            Ok(result) => result,
            Err(_) => Err(SqlerError::timeout(format!(
                "Command timed out after {} seconds",
                timeout_secs
            ))),
        }
    } else {
        run_command(cli).await
    }
}

/// Run the specified command
enum CommandOutcome {
    Done,
    Check(CheckReport),
}

async fn run_command(cli: &Cli) -> Result<CommandOutcome, SqlerError> {
    // Helper to get database URL (required for most commands)
    let get_db_url = || -> Result<String, SqlerError> {
        cli.database_url.clone().ok_or_else(|| {
            SqlerError::execution(
                "DATABASE_URL not set. Use --database-url or set DATABASE_URL environment variable.",
            )
        })
    };

    // Helper to get root database URL (falls back to database URL)
    let get_root_url = || -> Result<String, SqlerError> {
        cli.root_database_url
            .clone()
            .or_else(|| cli.database_url.clone())
            .ok_or_else(|| {
                SqlerError::execution(
                    "Neither ROOT_DATABASE_URL nor DATABASE_URL is set. Use --root-database-url, --database-url, or set environment variables.",
                )
            })
    };

    let dry_run = cli.dry_run;
    let verbose = cli.verbose;
    let connect_timeout = cli.connect_timeout.map(Duration::from_secs);
    let statement_timeout = cli.statement_timeout.map(Duration::from_secs);

    match &cli.command {
        Commands::CreateDb => {
            create_db(&get_root_url()?, dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::DropDb => {
            drop_db(&get_root_url()?, dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::RecreateDb => {
            recreate_db(&get_root_url()?, dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::CleanDb => {
            clean_db(&get_db_url()?, dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::Migrate(args) => {
            if args.check && args.command.is_some() {
                Err(SqlerError::execution(
                    "--check cannot be combined with the 'down' subcommand",
                ))
            } else if args.check {
                let report =
                    migrate_check(&get_db_url()?, connect_timeout, statement_timeout).await?;
                Ok(CommandOutcome::Check(report))
            } else if let Some(MigrateCommand::Down { count, to }) = &args.command {
                migrate_down(
                    &get_db_url()?,
                    *count,
                    to.clone(),
                    args.no_lock,
                    args.lock_timeout,
                    connect_timeout,
                    statement_timeout,
                    dry_run,
                    verbose,
                )
                .await?;
                Ok(CommandOutcome::Done)
            } else {
                // Regular migrate (forward)
                migrate(
                    &get_db_url()?,
                    args.pattern.clone(),
                    args.force,
                    args.status,
                    args.transaction,
                    args.no_lock,
                    args.lock_timeout,
                    connect_timeout,
                    statement_timeout,
                    dry_run,
                    verbose,
                    cli.json,
                )
                .await?;
                Ok(CommandOutcome::Done)
            }
        }
        Commands::Seed { filename } => {
            seed(&get_db_url()?, &cli.env, filename.clone(), dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::SetPermissions => {
            set_permissions(&get_root_url()?, dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::Query { sql } => {
            query(&get_db_url()?, sql.clone(), dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
        Commands::QueryFile { file } => {
            query_file(&get_db_url()?, file.clone(), dry_run, verbose)
                .await
                .map_err(SqlerError::from)?;
            Ok(CommandOutcome::Done)
        }
    }
}

/// Handle the result of command execution
fn handle_result(
    result: Result<CommandOutcome, SqlerError>,
    json_output: bool,
    duration: Duration,
) -> ! {
    let duration_ms = duration.as_millis() as u64;

    match result {
        Ok(CommandOutcome::Done) => {
            if json_output {
                let output = JsonOutput::success()
                    .with_timing(duration_ms)
                    .with_summary(SummaryInfo::default());
                println!("{}", output.to_json());
            }
            std::process::exit(exit_codes::SUCCESS);
        }
        Ok(CommandOutcome::Check(report)) => {
            let exit_code = if report.passed {
                exit_codes::SUCCESS
            } else {
                exit_codes::MIGRATION_DRIFT
            };

            if json_output {
                let error = report.failure_message.as_ref().map(|message| ErrorInfo {
                    code: exit_codes::MIGRATION_DRIFT,
                    category: "migration_drift".to_string(),
                    message: message.clone(),
                    details: None,
                });
                let output = JsonOutput {
                    status: if report.passed {
                        Status::Ok
                    } else {
                        Status::Error
                    },
                    migrations: Some(report.migrations),
                    error,
                    timing: Some(TimingInfo {
                        total_ms: duration_ms,
                        connection_ms: None,
                    }),
                    summary: Some(SummaryInfo {
                        applied: Some(report.applied),
                        pending: Some(report.pending),
                        modified: Some(report.modified),
                        missing: Some(report.missing),
                        ..SummaryInfo::default()
                    }),
                };
                println!("{}", output.to_json());
            } else {
                println!("Migration Check:");
                println!("{:-<72}", "");
                for migration in &report.migrations {
                    let state = match migration.state {
                        MigrationState::Applied => "applied",
                        MigrationState::Pending => "pending",
                        MigrationState::Modified => "modified",
                        MigrationState::Missing => "missing",
                        _ => unreachable!("check reports only classification states"),
                    };
                    let applied_at = migration
                        .applied_at
                        .as_deref()
                        .map(|value| format!(" ({value})"))
                        .unwrap_or_default();
                    println!("  [{state}] {}{applied_at}", migration.filename);
                }
                println!("{:-<72}", "");
                println!(
                    "Summary: {} applied, {} pending, {} modified, {} missing",
                    report.applied, report.pending, report.modified, report.missing
                );
                if report.passed {
                    println!("PASS: migration files and tracking ledger match exactly");
                } else {
                    println!(
                        "FAIL: {}",
                        report
                            .failure_message
                            .as_deref()
                            .unwrap_or("migration drift detected")
                    );
                }
            }

            std::process::exit(exit_code);
        }
        Err(e) => {
            let exit_code = e.exit_code();

            if json_output {
                let output = JsonOutput::from_error(&e).with_timing(duration_ms);
                println!("{}", output.to_json());
            } else {
                eprintln!("Error: {}", e);
            }

            std::process::exit(exit_code);
        }
    }
}
