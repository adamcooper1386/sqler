//! File discovery and management utilities for SQL files
//!
//! This module provides functions to discover SQL files, filter by environment,
//! and match files by pattern.

use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static SQL_DIR_OVERRIDE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Set the SQL directory override (from CLI arg or env var)
pub fn set_sql_dir_override(dir: Option<PathBuf>) {
    let _ = SQL_DIR_OVERRIDE.set(dir);
}

/// Get the SQL directory path from the project root
pub fn get_sql_dir() -> Result<PathBuf> {
    // Check for override first (from CLI arg or env var)
    if let Some(Some(dir)) = SQL_DIR_OVERRIDE.get() {
        if dir.exists() {
            return Ok(dir.clone());
        } else {
            return Err(anyhow::anyhow!(
                "SQL directory specified but not found: {}",
                dir.display()
            ));
        }
    }

    let current_dir = std::env::current_dir()?;

    // Check if we're already in the sql/sql directory
    if current_dir.file_name().and_then(|n| n.to_str()) == Some("sql")
        && current_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("sql")
    {
        return Ok(current_dir);
    }

    // Check if we're in the sql crate directory and sql/sql exists
    if current_dir.ends_with("sql") && current_dir.join("sql").exists() {
        return Ok(current_dir.join("sql"));
    }

    // Check if sql/sql exists from current directory (workspace root)
    if current_dir.join("sql").join("sql").exists() {
        return Ok(current_dir.join("sql").join("sql"));
    }

    // Try parent directories
    let mut dir = current_dir.as_path();
    while let Some(parent) = dir.parent() {
        if parent.join("sql").join("sql").exists() {
            return Ok(parent.join("sql").join("sql"));
        }
        dir = parent;
    }

    Err(anyhow::anyhow!(
        "Could not find sql directory. Expected either:\n\
         - 'sql/sql' (when running from workspace root)\n\
         - 'sql' (when running from sql crate directory)\n\
         Please run from the correct directory or ensure SQL files are present."
    ))
}

/// Parse environment from filename (e.g., "01-seed-dev.sql" -> Some("dev"))
pub fn parse_environment_from_filename(filename: &str) -> Option<&str> {
    // Check for patterns like:
    // - seed-dev.sql (environment at end)
    // - seed-prod.sql (environment at end)
    // - 01-seed-test.sql (environment at end)
    // - 01-dev-unit.sql (environment in middle)
    // - migration-staging.sql (environment at end)

    let name = filename.trim_end_matches(".sql");

    // Common environment suffixes
    let environments = ["dev", "test", "staging", "prod", "production", "local"];

    for env in &environments {
        // Check for environment at the end: name-env
        if name.ends_with(&format!("-{}", env)) {
            return Some(env);
        }
        // Check for environment in the middle: prefix-env-suffix
        if name.contains(&format!("-{}-", env)) {
            return Some(env);
        }
    }

    None
}

/// Determine if a seed file should be included based on environment filter
pub fn should_include_seed_file(filename: &str, env_filter: Option<&str>) -> bool {
    let file_env = parse_environment_from_filename(filename);

    match (file_env, env_filter) {
        // If file has no environment, always include it
        (None, _) => true,
        // If no filter specified, only include files without environment
        (Some(_), None) => false,
        // If filter specified, include if environments match
        (Some(file_env), Some(filter)) => file_env == filter,
    }
}

/// Find SQL file by pattern in a directory (excludes .down.sql rollback files)
/// Pattern can be:
/// - Exact filename: "01-create-schema.sql"
/// - Number prefix: "01" (matches "01-create-schema.sql")
/// - Name without extension: "create-schema" (matches "01-create-schema.sql")
pub fn find_sql_file_by_pattern(dir: &Path, pattern: &str) -> Result<PathBuf> {
    // If pattern is already a valid file and not a down migration, return it
    if pattern.ends_with(".sql") && !pattern.ends_with(".down.sql") {
        let path = dir.join(pattern);
        if path.exists() {
            return Ok(path);
        }
    }

    // Try pattern with .sql extension (not .down.sql)
    let with_extension = format!("{}.sql", pattern);
    let path = dir.join(&with_extension);
    if path.exists() && !is_down_migration(&path) {
        return Ok(path);
    }

    // Try pattern with .up.sql extension
    let with_up_extension = format!("{}.up.sql", pattern);
    let path = dir.join(&with_up_extension);
    if path.exists() {
        return Ok(path);
    }

    // Read directory and look for matches
    let entries = std::fs::read_dir(dir)?;
    let mut candidates = Vec::new();

    for entry in entries {
        let entry = entry?;
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();

        if !file_name.ends_with(".sql") {
            continue;
        }

        // Skip .down.sql files (rollback migrations)
        if file_name.ends_with(".down.sql") {
            continue;
        }

        // Check various matching patterns
        if file_name == pattern
            || file_name == with_extension
            || file_name == with_up_extension
            || file_name.starts_with(&format!("{}-", pattern))
            || file_name.starts_with(&format!("{}.", pattern))
            || file_name.contains(&format!("-{}.sql", pattern))
            || file_name.contains(&format!("-{}.up.sql", pattern))
            || file_name.contains(&format!("-{}-", pattern))
        {
            candidates.push((file_name.to_string(), entry.path()));
        }
    }

    match candidates.len() {
        0 => Err(anyhow::anyhow!(
            "No SQL file found matching pattern '{}' in {}",
            pattern,
            dir.display()
        )),
        1 => Ok(candidates[0].1.clone()),
        _ => {
            // Multiple matches, try to find the best one
            // Prefer exact matches after number prefix, and prefer .sql over .up.sql
            for (name, path) in &candidates {
                if name.starts_with(&format!("{}-", pattern)) && !name.ends_with(".up.sql") {
                    return Ok(path.clone());
                }
            }
            // Then try .up.sql
            for (name, path) in &candidates {
                if name.starts_with(&format!("{}-", pattern)) {
                    return Ok(path.clone());
                }
            }

            // If no exact prefix match, return error with all candidates
            let names: Vec<String> = candidates.iter().map(|(n, _)| n.clone()).collect();
            Err(anyhow::anyhow!(
                "Multiple SQL files match pattern '{}': {}",
                pattern,
                names.join(", ")
            ))
        }
    }
}

/// List all SQL files in a directory, optionally filtered by environment
pub fn list_sql_files(dir: &Path, env_filter: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.extension().and_then(|s| s.to_str()) == Some("sql") {
            let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");

            if env_filter.is_none() || should_include_seed_file(file_name, env_filter) {
                files.push(path);
            }
        }
    }

    // Sort files for consistent ordering
    files.sort();
    Ok(files)
}

/// Recursively collect all SQL files from a directory and its subdirectories
///
/// By default, excludes `.down.sql` files (rollback migrations).
/// Use `list_sql_files_recursive_include_down` if you need down migrations.
pub fn list_sql_files_recursive(dir: &Path, env_filter: Option<&str>) -> Result<Vec<PathBuf>> {
    list_sql_files_recursive_filtered(dir, env_filter, true)
}

/// Recursively collect SQL files with control over down migration filtering
fn list_sql_files_recursive_filtered(
    dir: &Path,
    env_filter: Option<&str>,
    exclude_down: bool,
) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    if !dir.exists() {
        return Ok(files);
    }

    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            // Skip certain directories
            let dir_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

            if dir_name == "old" || dir_name == "backup" || dir_name == "archive" {
                continue;
            }

            // Recursively collect from subdirectories
            files.extend(list_sql_files_recursive_filtered(&path, env_filter, exclude_down)?);
        } else if path.extension().and_then(|s| s.to_str()) == Some("sql") {
            // Skip .down.sql files if filtering is enabled
            if exclude_down && is_down_migration(&path) {
                continue;
            }

            let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");

            if env_filter.is_none() || should_include_seed_file(file_name, env_filter) {
                files.push(path);
            }
        }
    }

    // Sort files for consistent ordering
    // This will naturally sort by subdirectory name first (alpha before beta)
    // then by file name within each subdirectory
    files.sort();
    Ok(files)
}

/// Check if a file is a down migration (ends with .down.sql)
pub fn is_down_migration(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".down.sql")
}

/// Check if a file is an up migration (ends with .up.sql or .sql but not .down.sql)
pub fn is_up_migration(path: &Path) -> bool {
    let path_str = path.to_string_lossy();
    path_str.ends_with(".sql") && !path_str.ends_with(".down.sql")
}

/// Get the base name of a migration (without .up.sql, .down.sql, or .sql suffix)
///
/// Examples:
/// - "01-create-users.up.sql" -> "01-create-users"
/// - "01-create-users.down.sql" -> "01-create-users"
/// - "01-create-users.sql" -> "01-create-users"
pub fn get_migration_base_name(path: &Path) -> String {
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");

    if filename.ends_with(".up.sql") {
        filename.trim_end_matches(".up.sql").to_string()
    } else if filename.ends_with(".down.sql") {
        filename.trim_end_matches(".down.sql").to_string()
    } else if filename.ends_with(".sql") {
        filename.trim_end_matches(".sql").to_string()
    } else {
        filename.to_string()
    }
}

/// Given an up migration path, find the corresponding down migration file
///
/// For "01-create-users.up.sql", looks for "01-create-users.down.sql" in the same directory.
/// For "01-create-users.sql", also looks for "01-create-users.down.sql" in the same directory.
///
/// Returns None if no down file exists.
pub fn find_down_migration(up_path: &Path) -> Option<PathBuf> {
    let parent = up_path.parent()?;
    let base_name = get_migration_base_name(up_path);
    let down_filename = format!("{}.down.sql", base_name);
    let down_path = parent.join(&down_filename);

    if down_path.exists() {
        Some(down_path)
    } else {
        None
    }
}

/// Recursively search for a SQL file matching the pattern
pub fn find_sql_file_recursive(dir: &Path, pattern: &str) -> Result<Option<PathBuf>> {
    if !dir.exists() {
        return Ok(None);
    }

    // First check in the current directory
    if let Ok(file) = find_sql_file_by_pattern(dir, pattern) {
        return Ok(Some(file));
    }

    // Then check subdirectories
    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            if let Some(found) = find_sql_file_recursive(&path, pattern)? {
                return Ok(Some(found));
            }
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_environment_parsing_with_middle_position() {
        // Regression test: environment can be in the middle of filename (01-dev-unit.sql)
        // or at the end (01-seed-dev.sql)
        assert_eq!(
            parse_environment_from_filename("01-dev-unit.sql"),
            Some("dev")
        );
        assert_eq!(
            parse_environment_from_filename("02-dev-integration.sql"),
            Some("dev")
        );
        assert_eq!(
            parse_environment_from_filename("03-dev-app.sql"),
            Some("dev")
        );
        assert_eq!(
            parse_environment_from_filename("04-prod-sys.sql"),
            Some("prod")
        );

        // Test filtering logic works correctly for middle-positioned environments
        assert!(!should_include_seed_file("01-dev-unit.sql", Some("prod")));
        assert!(!should_include_seed_file(
            "02-dev-integration.sql",
            Some("prod")
        ));
        assert!(!should_include_seed_file("03-dev-app.sql", Some("prod")));
        assert!(should_include_seed_file("04-prod-sys.sql", Some("prod")));

        // Test filtering for dev environment
        assert!(should_include_seed_file("01-dev-unit.sql", Some("dev")));
        assert!(should_include_seed_file(
            "02-dev-integration.sql",
            Some("dev")
        ));
        assert!(should_include_seed_file("03-dev-app.sql", Some("dev")));
        assert!(!should_include_seed_file("04-prod-sys.sql", Some("dev")));
    }

    #[test]
    fn test_parse_environment_from_filename() {
        assert_eq!(
            parse_environment_from_filename("01-seed-dev.sql"),
            Some("dev")
        );
        assert_eq!(
            parse_environment_from_filename("seed-prod.sql"),
            Some("prod")
        );
        assert_eq!(
            parse_environment_from_filename("02-data-test.sql"),
            Some("test")
        );
        assert_eq!(
            parse_environment_from_filename("migration-staging.sql"),
            Some("staging")
        );
        assert_eq!(
            parse_environment_from_filename("01-create-schema.sql"),
            None
        );
        assert_eq!(parse_environment_from_filename("seed.sql"), None);
    }

    #[test]
    fn test_should_include_seed_file() {
        // File with no environment should always be included
        assert!(should_include_seed_file("01-seed.sql", None));
        assert!(should_include_seed_file("01-seed.sql", Some("dev")));
        assert!(should_include_seed_file("01-seed.sql", Some("prod")));

        // File with environment should only be included with matching filter
        assert!(!should_include_seed_file("01-seed-dev.sql", None));
        assert!(should_include_seed_file("01-seed-dev.sql", Some("dev")));
        assert!(!should_include_seed_file("01-seed-dev.sql", Some("prod")));

        assert!(!should_include_seed_file("seed-prod.sql", None));
        assert!(!should_include_seed_file("seed-prod.sql", Some("dev")));
        assert!(should_include_seed_file("seed-prod.sql", Some("prod")));
    }

    #[test]
    fn test_find_sql_file_by_pattern() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create test files
        fs::write(dir.join("01-create-schema.sql"), "CREATE TABLE test;")?;
        fs::write(dir.join("02-add-users.sql"), "INSERT INTO users;")?;
        fs::write(dir.join("03-seed-data.sql"), "INSERT INTO data;")?;

        // Test exact filename
        let found = find_sql_file_by_pattern(dir, "01-create-schema.sql")?;
        assert_eq!(found.file_name().unwrap(), "01-create-schema.sql");

        // Test number prefix
        let found = find_sql_file_by_pattern(dir, "01")?;
        assert_eq!(found.file_name().unwrap(), "01-create-schema.sql");

        // Test name without extension
        let found = find_sql_file_by_pattern(dir, "02-add-users")?;
        assert_eq!(found.file_name().unwrap(), "02-add-users.sql");

        // Test partial name match
        let found = find_sql_file_by_pattern(dir, "03")?;
        assert_eq!(found.file_name().unwrap(), "03-seed-data.sql");

        // Test non-existent file
        let result = find_sql_file_by_pattern(dir, "99-nonexistent");
        assert!(result.is_err());

        Ok(())
    }

    #[test]
    fn test_find_sql_file_ambiguous() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create files that don't have clear prefix priority
        fs::write(dir.join("migration-01.sql"), "")?;
        fs::write(dir.join("seed-01.sql"), "")?;

        // Should return error for ambiguous pattern "01"
        let result = find_sql_file_by_pattern(dir, "01");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Multiple"));

        Ok(())
    }

    #[test]
    fn test_list_sql_files() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create test files
        fs::write(dir.join("01-schema.sql"), "")?;
        fs::write(dir.join("02-seed.sql"), "")?;
        fs::write(dir.join("03-seed-dev.sql"), "")?;
        fs::write(dir.join("04-seed-prod.sql"), "")?;
        fs::write(dir.join("readme.txt"), "")?; // Non-SQL file

        // List all SQL files (no env filter)
        let files = list_sql_files(dir, None)?;
        assert_eq!(files.len(), 4); // All SQL files

        // List dev files
        let files = list_sql_files(dir, Some("dev"))?;
        assert_eq!(files.len(), 3); // Files without env + dev files

        // List prod files
        let files = list_sql_files(dir, Some("prod"))?;
        assert_eq!(files.len(), 3); // Files without env + prod files

        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_basic() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create directory structure
        fs::create_dir_all(dir.join("subdir"))?;

        // Create test files
        fs::write(dir.join("01-root.sql"), "")?;
        fs::write(dir.join("subdir/02-nested.sql"), "")?;

        let files = list_sql_files_recursive(dir, None)?;
        assert_eq!(files.len(), 2);

        // Should be sorted alphabetically by full path
        assert!(files[0].ends_with("01-root.sql"));
        assert!(files[1].ends_with("02-nested.sql"));

        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_skips_excluded_dirs() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create directories including ones that should be skipped
        fs::create_dir_all(dir.join("old"))?;
        fs::create_dir_all(dir.join("backup"))?;
        fs::create_dir_all(dir.join("archive"))?;
        fs::create_dir_all(dir.join("features"))?;

        // Create files in each
        fs::write(dir.join("01-main.sql"), "")?;
        fs::write(dir.join("old/02-old.sql"), "")?;
        fs::write(dir.join("backup/03-backup.sql"), "")?;
        fs::write(dir.join("archive/04-archive.sql"), "")?;
        fs::write(dir.join("features/05-feature.sql"), "")?;

        let files = list_sql_files_recursive(dir, None)?;

        // Should only include main and features, not old/backup/archive
        assert_eq!(files.len(), 2);

        let file_names: Vec<&str> = files
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
            .collect();
        assert!(file_names.contains(&"01-main.sql"));
        assert!(file_names.contains(&"05-feature.sql"));
        assert!(!file_names.contains(&"02-old.sql"));
        assert!(!file_names.contains(&"03-backup.sql"));
        assert!(!file_names.contains(&"04-archive.sql"));

        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_with_env_filter() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::create_dir_all(dir.join("subdir"))?;

        // Create files with various environments
        fs::write(dir.join("01-base.sql"), "")?;
        fs::write(dir.join("02-seed-dev.sql"), "")?;
        fs::write(dir.join("subdir/03-data-prod.sql"), "")?;
        fs::write(dir.join("subdir/04-common.sql"), "")?;

        // Filter for dev
        let dev_files = list_sql_files_recursive(dir, Some("dev"))?;
        assert_eq!(dev_files.len(), 3); // base, seed-dev, common

        // Filter for prod
        let prod_files = list_sql_files_recursive(dir, Some("prod"))?;
        assert_eq!(prod_files.len(), 3); // base, data-prod, common

        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_empty_dir() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let files = list_sql_files_recursive(temp_dir.path(), None)?;
        assert!(files.is_empty());
        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_nonexistent_dir() -> Result<()> {
        let files = list_sql_files_recursive(Path::new("/nonexistent/path"), None)?;
        assert!(files.is_empty());
        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_deeply_nested() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create deep nesting
        fs::create_dir_all(dir.join("a/b/c"))?;

        fs::write(dir.join("01-root.sql"), "")?;
        fs::write(dir.join("a/02-level1.sql"), "")?;
        fs::write(dir.join("a/b/03-level2.sql"), "")?;
        fs::write(dir.join("a/b/c/04-level3.sql"), "")?;

        let files = list_sql_files_recursive(dir, None)?;
        assert_eq!(files.len(), 4);

        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_in_root() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::write(dir.join("01-schema.sql"), "")?;

        let found = find_sql_file_recursive(dir, "01")?;
        assert!(found.is_some());
        assert!(found.unwrap().ends_with("01-schema.sql"));

        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_in_subdir() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::create_dir_all(dir.join("features"))?;
        fs::write(dir.join("features/02-billing.sql"), "")?;

        let found = find_sql_file_recursive(dir, "02")?;
        assert!(found.is_some());
        assert!(found.unwrap().ends_with("02-billing.sql"));

        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_prefers_root() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create same-prefix file in root and subdir
        fs::create_dir_all(dir.join("subdir"))?;
        fs::write(dir.join("01-root.sql"), "")?;
        fs::write(dir.join("subdir/01-nested.sql"), "")?;

        // Should find root first
        let found = find_sql_file_recursive(dir, "01")?;
        assert!(found.is_some());
        assert!(found.unwrap().ends_with("01-root.sql"));

        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_not_found() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::write(dir.join("01-schema.sql"), "")?;

        let found = find_sql_file_recursive(dir, "99")?;
        assert!(found.is_none());

        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_nonexistent_dir() -> Result<()> {
        let found = find_sql_file_recursive(Path::new("/nonexistent"), "01")?;
        assert!(found.is_none());
        Ok(())
    }

    #[test]
    fn test_find_sql_file_recursive_by_full_name() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::create_dir_all(dir.join("nested"))?;
        fs::write(dir.join("nested/my-migration.sql"), "")?;

        let found = find_sql_file_recursive(dir, "my-migration")?;
        assert!(found.is_some());

        let found = find_sql_file_recursive(dir, "my-migration.sql")?;
        assert!(found.is_some());

        Ok(())
    }

    // Note: get_sql_dir and set_sql_dir_override use a OnceLock which can only be set once
    // per process, making them difficult to test in isolation. The override behavior is
    // implicitly tested through integration usage. Testing would require either:
    // 1. Running each test in a separate process
    // 2. Refactoring to use dependency injection
    // 3. Using a test-specific reset mechanism

    // ==================== Rollback support tests ====================

    #[test]
    fn test_is_down_migration() {
        assert!(is_down_migration(Path::new("01-users.down.sql")));
        assert!(is_down_migration(Path::new("/path/to/01-users.down.sql")));
        assert!(is_down_migration(Path::new("features/02-billing.down.sql")));

        assert!(!is_down_migration(Path::new("01-users.sql")));
        assert!(!is_down_migration(Path::new("01-users.up.sql")));
        assert!(!is_down_migration(Path::new("down.sql"))); // not a .down.sql pattern
    }

    #[test]
    fn test_is_up_migration() {
        assert!(is_up_migration(Path::new("01-users.sql")));
        assert!(is_up_migration(Path::new("01-users.up.sql")));
        assert!(is_up_migration(Path::new("/path/to/migrations/01-users.sql")));

        assert!(!is_up_migration(Path::new("01-users.down.sql")));
        assert!(!is_up_migration(Path::new("01-users.txt")));
    }

    #[test]
    fn test_get_migration_base_name() {
        assert_eq!(
            get_migration_base_name(Path::new("01-create-users.up.sql")),
            "01-create-users"
        );
        assert_eq!(
            get_migration_base_name(Path::new("01-create-users.down.sql")),
            "01-create-users"
        );
        assert_eq!(
            get_migration_base_name(Path::new("01-create-users.sql")),
            "01-create-users"
        );
        assert_eq!(
            get_migration_base_name(Path::new("/path/to/02-add-posts.up.sql")),
            "02-add-posts"
        );
        assert_eq!(
            get_migration_base_name(Path::new("no-extension")),
            "no-extension"
        );
    }

    #[test]
    fn test_find_down_migration_exists() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create up and down migration pair
        fs::write(dir.join("01-users.up.sql"), "CREATE TABLE users;")?;
        fs::write(dir.join("01-users.down.sql"), "DROP TABLE users;")?;

        let up_path = dir.join("01-users.up.sql");
        let down = find_down_migration(&up_path);

        assert!(down.is_some());
        assert!(down.unwrap().ends_with("01-users.down.sql"));

        Ok(())
    }

    #[test]
    fn test_find_down_migration_for_plain_sql() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create plain .sql with corresponding .down.sql
        fs::write(dir.join("01-users.sql"), "CREATE TABLE users;")?;
        fs::write(dir.join("01-users.down.sql"), "DROP TABLE users;")?;

        let up_path = dir.join("01-users.sql");
        let down = find_down_migration(&up_path);

        assert!(down.is_some());
        assert!(down.unwrap().ends_with("01-users.down.sql"));

        Ok(())
    }

    #[test]
    fn test_find_down_migration_not_exists() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create only up migration, no down
        fs::write(dir.join("01-users.up.sql"), "CREATE TABLE users;")?;

        let up_path = dir.join("01-users.up.sql");
        let down = find_down_migration(&up_path);

        assert!(down.is_none());

        Ok(())
    }

    #[test]
    fn test_find_down_migration_in_subdirectory() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        fs::create_dir_all(dir.join("features"))?;
        fs::write(dir.join("features/02-billing.up.sql"), "CREATE TABLE billing;")?;
        fs::write(dir.join("features/02-billing.down.sql"), "DROP TABLE billing;")?;

        let up_path = dir.join("features/02-billing.up.sql");
        let down = find_down_migration(&up_path);

        assert!(down.is_some());
        assert!(down.unwrap().ends_with("02-billing.down.sql"));

        Ok(())
    }

    #[test]
    fn test_list_sql_files_recursive_excludes_down_migrations() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let dir = temp_dir.path();

        // Create mixed migration files
        fs::write(dir.join("01-users.up.sql"), "")?;
        fs::write(dir.join("01-users.down.sql"), "")?;
        fs::write(dir.join("02-posts.sql"), "")?;
        fs::write(dir.join("02-posts.down.sql"), "")?;

        let files = list_sql_files_recursive(dir, None)?;

        // Should only include up migrations, not down migrations
        assert_eq!(files.len(), 2);

        let filenames: Vec<&str> = files
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
            .collect();

        assert!(filenames.contains(&"01-users.up.sql"));
        assert!(filenames.contains(&"02-posts.sql"));
        assert!(!filenames.contains(&"01-users.down.sql"));
        assert!(!filenames.contains(&"02-posts.down.sql"));

        Ok(())
    }
}
