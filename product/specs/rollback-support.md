# Rollback Support Specification

**Status:** Complete
**Priority:** P1
**Started:** 2026-01-18
**Completed:** 2026-01-18

## Goal

Enable developers to undo migrations by running "down" migration files. This completes the migration lifecycle by allowing controlled rollbacks during development and emergency production fixes.

## Non-Goals

- Automatic rollback generation (users write their own down migrations)
- Transaction wrapping (separate feature)
- Rollback of seed data
- Cascading rollbacks across dependent migrations

## Design

### File Convention

Migrations can use two naming conventions:

**Convention 1: Separate up/down files (recommended for new projects)**
```
migrations/
├── 01-create-users.up.sql
├── 01-create-users.down.sql
├── 02-add-posts.up.sql
├── 02-add-posts.down.sql
```

**Convention 2: Plain files without down migrations**
```
migrations/
├── 01-create-users.sql      # No rollback available
├── 02-add-posts.sql         # No rollback available
```

**Mixed convention supported:**
```
migrations/
├── 01-create-users.sql      # Legacy, no rollback
├── 02-add-posts.up.sql      # Has rollback
├── 02-add-posts.down.sql
```

### File Matching Rules

1. A file ending in `.up.sql` is a forward migration
2. A file ending in `.down.sql` is a rollback migration (never executed by `migrate` forward)
3. A file ending in `.sql` (not `.up.sql` or `.down.sql`) is a forward migration with no rollback
4. Down files are matched by replacing `.up.sql` with `.down.sql` or appending `.down.sql` before `.sql`

**Matching examples:**
| Up Migration | Expected Down Migration |
|--------------|------------------------|
| `01-create-users.up.sql` | `01-create-users.down.sql` |
| `01-create-users.sql` | `01-create-users.down.sql` (optional) |
| `features/02-billing.up.sql` | `features/02-billing.down.sql` |

### CLI Commands

```bash
# Roll back the most recently applied migration
sqler migrate down

# Roll back N most recent migrations
sqler migrate down <n>

# Roll back to a specific migration (exclusive - that migration stays applied)
sqler migrate down --to <pattern>

# Show what would be rolled back without executing
sqler migrate down --dry-run
sqler migrate down 3 --dry-run

# Show migration status (existing command, enhanced)
sqler migrate --status
```

### Command Behavior

**`migrate down` (no arguments)**
- Rolls back exactly 1 migration (most recently applied)
- Errors if no migrations are applied
- Errors if the migration has no down file

**`migrate down <n>`**
- Rolls back up to N migrations in reverse application order
- Stops early if a migration has no down file (with warning)
- Errors if N > number of applied migrations

**`migrate down --to <pattern>`**
- Rolls back all migrations applied AFTER the matched migration
- The matched migration itself stays applied
- Pattern matching works same as `migrate <pattern>` (number prefix, name, etc.)
- Errors if pattern doesn't match an applied migration

### Tracking Table Changes

The existing `_sqler_migrations` table schema remains unchanged:
```sql
CREATE TABLE IF NOT EXISTS _sqler_migrations (
    id SERIAL PRIMARY KEY,
    filename TEXT NOT NULL UNIQUE,
    checksum TEXT NOT NULL,
    applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
```

On rollback:
- Delete the row for the rolled-back migration
- This makes the migration "pending" again for future `migrate` runs

### Status Output Enhancement

```
Migration Status:
------------------------------------------------------------
  [applied]   01-create-users.up.sql        (2024-01-15 10:30:00) [rollback: yes]
  [applied]   02-add-posts.sql              (2024-01-15 10:30:01) [rollback: no]
  [modified]  03-billing.up.sql             (checksum mismatch)   [rollback: yes]
  [pending]   04-analytics.up.sql                                 [rollback: yes]
------------------------------------------------------------
Applied: 3 | Pending: 1 | With rollback: 3
```

### Error Cases

| Scenario | Behavior |
|----------|----------|
| `migrate down` with no applied migrations | Error: "No migrations to roll back" |
| `migrate down` with no down file | Error: "Migration '01-create-users.sql' has no rollback file" |
| `migrate down 5` with only 3 applied | Error: "Cannot roll back 5 migrations, only 3 are applied" |
| `migrate down --to unknown` | Error: "No applied migration matches 'unknown'" |
| `migrate down --to 04` (not applied) | Error: "Migration '04-analytics.up.sql' is not applied" |
| Down file execution fails | Error with SQL details, migration NOT removed from tracking |

### Dry Run Support

`--dry-run` shows what would happen:
```
$ sqler migrate down 2 --dry-run
[DRY RUN] Would roll back 2 migrations:
  1. 03-billing.up.sql (down file: 03-billing.down.sql)
  2. 02-add-posts.up.sql (down file: 02-add-posts.down.sql)
```

With `--verbose`, also shows the SQL content of each down file.

## Implementation

### File Changes

| File | Change |
|------|--------|
| `src/cli.rs` | Add `Down` subcommand to `MigrateCommand` enum |
| `src/operations/migration.rs` | Add `migrate_down()` function, refactor file discovery |
| `src/operations/tracking.rs` | Add `delete_migration_record()`, `get_applied_migrations_ordered()` |
| `src/file_utils.rs` | Add `find_down_migration()` helper |
| `src/main.rs` | Route `migrate down` to new handler |

### New Functions

**`file_utils.rs`:**
```rust
/// Given an up migration path, find the corresponding down migration
/// Returns None if no down file exists
pub fn find_down_migration(up_path: &Path) -> Option<PathBuf>;

/// Check if a file is a down migration (ends with .down.sql)
pub fn is_down_migration(path: &Path) -> bool;

/// Check if a file is an up migration (ends with .up.sql or .sql but not .down.sql)
pub fn is_up_migration(path: &Path) -> bool;

/// Get the canonical migration name (without .up.sql/.down.sql/.sql suffix)
pub fn get_migration_base_name(path: &Path) -> String;
```

**`tracking.rs`:**
```rust
/// Delete a migration record (used during rollback)
pub async fn delete_migration_record(pool: &PgPool, filename: &str) -> Result<()>;

/// Get applied migrations ordered by applied_at DESC (most recent first)
pub async fn get_applied_migrations_ordered(pool: &PgPool) -> Result<Vec<MigrationRecord>>;
```

**`migration.rs`:**
```rust
/// Roll back migrations
pub async fn migrate_down(
    pool: &PgPool,
    sql_dir: &Path,
    count: Option<usize>,      // None = 1, Some(n) = n
    to_pattern: Option<&str>,  // --to flag
    dry_run: bool,
) -> Result<()>;
```

### CLI Structure

```rust
#[derive(Subcommand)]
pub enum MigrateCommand {
    /// Roll back applied migrations
    Down {
        /// Number of migrations to roll back (default: 1)
        #[arg(value_name = "COUNT")]
        count: Option<usize>,

        /// Roll back to this migration (exclusive)
        #[arg(long, value_name = "PATTERN", conflicts_with = "count")]
        to: Option<String>,
    },
}

#[derive(Args)]
pub struct MigrateArgs {
    /// Migration pattern to run
    #[arg(value_name = "PATTERN")]
    pub pattern: Option<String>,

    /// Show migration status without running
    #[arg(long)]
    pub status: bool,

    /// Force re-run of a specific migration
    #[arg(short, long, requires = "pattern")]
    pub force: bool,

    /// Preview without executing
    #[arg(long)]
    pub dry_run: bool,

    #[command(subcommand)]
    pub command: Option<MigrateCommand>,
}
```

## Phases

### Phase 1: File Discovery Updates
- [ ] Add `is_down_migration()` function
- [ ] Add `is_up_migration()` function
- [ ] Add `find_down_migration()` function
- [ ] Add `get_migration_base_name()` function
- [ ] Update `discover_migrations()` to exclude `.down.sql` files
- [ ] Unit tests for all new functions

### Phase 2: Tracking Updates
- [ ] Add `delete_migration_record()` function
- [ ] Add `get_applied_migrations_ordered()` function
- [ ] Unit tests

### Phase 3: CLI Changes
- [ ] Add `MigrateCommand::Down` subcommand
- [ ] Add `count` and `--to` arguments
- [ ] Update main.rs routing

### Phase 4: Core Implementation
- [ ] Implement `migrate_down()` function
- [ ] Handle count-based rollback
- [ ] Handle `--to` pattern rollback
- [ ] Integrate dry-run support
- [ ] Error handling for missing down files

### Phase 5: Status Enhancement
- [ ] Update `--status` to show rollback availability
- [ ] Add summary line with counts

### Phase 6: Integration Tests
- [ ] Test `migrate down` (single)
- [ ] Test `migrate down N`
- [ ] Test `migrate down --to <pattern>`
- [ ] Test missing down file error
- [ ] Test dry-run output
- [ ] Test mixed convention (some with, some without down files)

### Phase 7: Documentation
- [ ] Update prd.md
- [ ] Update technical-overview.md
- [ ] Update --help text
- [ ] Mark spec complete

## Testing Strategy

**Unit tests:**
- File matching: up/down file pairing
- Base name extraction
- Down file detection

**Integration tests:**
- Full rollback workflow
- Partial rollback (down N)
- Rollback to specific point
- Error cases (no down file, no applied migrations)
- Re-migrate after rollback

## Open Questions

1. **Should `migrate down` without a down file skip or error?**
   - Recommendation: Error. Explicit is better than silent skip.
   - User can delete the tracking record manually if needed.

2. **Should we store down file checksum in tracking table?**
   - Recommendation: No, keep it simple. Down files can change.
   - We only care that the up migration checksum matches.

3. **What if down file exists but up was applied as plain `.sql`?**
   - Example: `01-users.sql` applied, later user adds `01-users.down.sql`
   - Recommendation: Support this. Match by base name, not exact filename.
