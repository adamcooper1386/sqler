//! Database seeding operations
//!
//! This module handles running seed scripts to populate the database with initial data.

use anyhow::Result;
use std::path::PathBuf;
use tracing::{debug, info, warn};

use crate::connection::{log_env_diagnostics, new_db_pool};
use crate::file_utils::{find_sql_file_by_pattern, get_sql_dir, should_include_seed_file};
use crate::operations::common::{execute_sql_file, preview_sql_file};

/// Run seed scripts (all or specific file)
pub async fn seed(
    db_url: &str,
    env: &str,
    filename: Option<String>,
    dry_run: bool,
    verbose: bool,
) -> Result<()> {
    let sql_dir = get_sql_dir()?;
    let seeds_dir = sql_dir.join("seeds");

    if !seeds_dir.exists() {
        return Err(anyhow::anyhow!(
            "Seeds directory not found: {}",
            seeds_dir.display()
        ));
    }

    // Use environment from CLI/env var
    let env_filter = Some(env);

    if dry_run {
        info!("[DRY-RUN] Environment filter for seeds: {:?}", env_filter);
    } else {
        info!("Environment filter for seeds: {:?}", env_filter);
    }

    let seed_files: Vec<PathBuf> = if let Some(pattern) = filename {
        // Run specific seed file
        if dry_run {
            info!(
                "[DRY-RUN] Would run specific seed file matching pattern: {}",
                pattern
            );
        } else {
            info!("Running specific seed file matching pattern: {}", pattern);
        }
        vec![find_sql_file_by_pattern(&seeds_dir, &pattern)?]
    } else {
        // Run all seed files with environment filtering
        if dry_run {
            info!(
                "[DRY-RUN] Would run seed files with environment filter: {:?}",
                env_filter
            );
        } else {
            info!(
                "Running all seed files with environment filter: {:?}",
                env_filter
            );
        }

        let mut files = Vec::new();
        let entries = std::fs::read_dir(&seeds_dir)?;

        for entry in entries {
            let entry = entry?;
            let path = entry.path();

            if path.extension().and_then(|s| s.to_str()) == Some("sql") {
                let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");

                if should_include_seed_file(file_name, env_filter) {
                    debug!("Including seed file: {}", file_name);
                    files.push(path);
                } else {
                    debug!(
                        "Skipping seed file due to environment filter: {}",
                        file_name
                    );
                }
            }
        }

        // Sort for consistent ordering
        files.sort();
        files
    };

    if seed_files.is_empty() {
        warn!("No seed files found to run");
        return Ok(());
    }

    if dry_run {
        info!("[DRY-RUN] Found {} seed file(s)", seed_files.len());
        for seed_file in seed_files {
            preview_sql_file(&seed_file, verbose)?;
        }
        info!("[DRY-RUN] Seed preview complete");
        return Ok(());
    }

    // Connect to database only when actually executing
    let db = match new_db_pool(db_url, 5).await {
        Ok(pool) => pool,
        Err(e) => {
            log_env_diagnostics();
            return Err(anyhow::anyhow!(
                "Failed to connect to database for seeding: {}",
                e
            ));
        }
    };

    info!("Found {} seed file(s) to run", seed_files.len());

    for seed_file in seed_files {
        let file_name = seed_file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        info!("Running seed: {}", file_name);

        match execute_sql_file(&db, &seed_file).await {
            Ok(_) => {
                debug!("Successfully completed seed: {}", file_name);
            }
            Err(e) => {
                // Check if it's a duplicate key error (common in re-seeding)
                let error_str = e.to_string();
                if error_str.contains("duplicate key") || error_str.contains("already exists") {
                    warn!(
                        "Seed file {} skipped due to existing data: {}",
                        file_name, e
                    );
                } else {
                    return Err(e);
                }
            }
        }
    }

    info!("All seed operations completed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_seed_validates_directory() {
        // This would need async runtime and mock database
        // For now, just test that the function compiles

        let temp_dir = TempDir::new().unwrap();
        let seeds_dir = temp_dir.path().join("sql").join("seeds");
        fs::create_dir_all(&seeds_dir).unwrap();

        // Would need async test
        // let result = seed(None).await;
    }
}
