# Migration Tracking Specification

**Status:** Complete
**Priority:** P0
**Started:** 2026-01-17
**Completed:** 2026-01-17

## Goal

Track which migrations have been applied so `sqler migrate` is idempotent. This enables reliable CI/CD deployments where migrations run before API restart without re-running already-applied migrations.

## Non-Goals

- Rollback support (separate feature)
- Migration locking for distributed environments
- Storing full migration history (only latest state)

## Design

### Tracking Table Schema

```sql
CREATE TABLE IF NOT EXISTS _sqler_migrations (
    id SERIAL PRIMARY KEY,
    filename TEXT NOT NULL UNIQUE,  -- relative path from migrations/
    checksum TEXT NOT NULL,         -- SHA-256 hex of file content
    applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
```

**Key decisions:**
- `filename` stores relative path (e.g., `01-schema.sql` or `features/02-billing.sql`) for uniqueness with subdirectories
- Checksum is SHA-256 of raw file bytes (catches all changes including whitespace)
- Table auto-created on first `migrate` run

### CLI Changes

```
sqler migrate              # Run pending migrations, skip applied
sqler migrate <pattern>    # Run specific pending migration
sqler migrate --status     # Show migration status (no execution)
sqler migrate --force <pattern>  # Re-run specific migration (requires pattern)
```

**--status output format:**
```
Migration Status:
------------------------------------------------------------
  [applied]  01-schema.sql                (2024-01-15 10:30:00)
  [applied]  02-users.sql                 (2024-01-15 10:30:01)
  [modified] 03-billing.sql               (checksum mismatch)
  [pending]  04-analytics.sql
------------------------------------------------------------
```

### Behavior

| Scenario | Action |
|----------|--------|
| Migration not in tracking table | Execute, then record |
| Migration applied, checksum matches | Skip silently |
| Migration applied, checksum differs | Warn and skip (suggest --force) |
| `--force` with pattern | Re-run and update checksum |
| `--force` without pattern | Error (too dangerous) |

### New Module: `src/operations/tracking.rs`

```rust
/// Represents a tracked migration record
pub struct MigrationRecord {
    pub id: i32,
    pub filename: String,
    pub checksum: String,
    pub applied_at: DateTime<Utc>,
}

/// Status of a migration file
pub enum MigrationStatus {
    Pending,
    Applied,
    Modified { old_checksum: String, new_checksum: String },
}

// Database operations
pub async fn ensure_tracking_table(db: &Db) -> Result<()>;
pub async fn get_applied_migrations(db: &Db) -> Result<Vec<MigrationRecord>>;
pub async fn get_migration_record(db: &Db, filename: &str) -> Result<Option<MigrationRecord>>;
pub async fn record_migration(db: &Db, filename: &str, checksum: &str) -> Result<()>;
pub async fn update_migration_checksum(db: &Db, filename: &str, checksum: &str) -> Result<()>;
pub async fn get_migration_status(db: &Db, filename: &str, checksum: &str) -> Result<MigrationStatus>;

// Utility functions
pub fn calculate_checksum(file_path: &Path) -> Result<String>;
pub fn get_relative_migration_path(migrations_dir: &Path, file_path: &Path) -> String;
```

## File Changes

| File | Change |
|------|--------|
| `Cargo.toml` | Add `sha2 = "0.10"` |
| `src/operations/tracking.rs` | **New** - all tracking logic |
| `src/operations/mod.rs` | Add `pub mod tracking;` |
| `src/cli.rs` | Add `force: bool` and `status: bool` to Migrate |
| `src/main.rs` | Pass new args to migrate() |
| `src/operations/migration.rs` | Integrate tracking checks |

## Implementation Phases

### Phase 1: Core Infrastructure ✅
- [x] Add sha2 dependency to Cargo.toml
- [x] Create tracking.rs with:
  - [x] MigrationRecord struct
  - [x] MigrationStatus enum
  - [x] calculate_checksum() function
  - [x] get_relative_migration_path() function
  - [x] Unit tests for pure functions
- [x] Export module in mod.rs

### Phase 2: Database Operations ✅
- [x] ensure_tracking_table()
- [x] get_applied_migrations()
- [x] get_migration_record()
- [x] record_migration()
- [x] update_migration_checksum()
- [x] get_migration_status()

### Phase 3: CLI Changes ✅
- [x] Add `--force` flag (short: `-f`)
- [x] Add `--status` flag
- [x] Update main.rs dispatch

### Phase 4: Integration ✅
- [x] Update migrate() signature
- [x] Add tracking checks to execution loop
- [x] Implement show_migration_status()
- [x] Handle checksum mismatch warnings

### Phase 5: Documentation ✅
- [x] Update prd.md (Planned → Current)
- [x] Update technical-overview.md
- [x] Mark this spec complete

## Testing

**Unit tests (no database):**
- [x] Checksum calculation consistency
- [x] Checksum differs for different content
- [x] Relative path extraction

**Integration tests (requires PostgreSQL):**
1. Fresh migrate creates tracking table and records
2. Second migrate skips all (idempotent)
3. --status shows correct states
4. Modified file shows warning
5. --force re-runs and updates checksum

## Migration Path

No breaking changes. Existing users:
1. First `migrate` after upgrade creates `_sqler_migrations` table
2. All migrations run (none tracked yet)
3. Subsequent runs skip already-applied migrations

Users with existing databases should run `migrate` once to populate tracking, then it's idempotent.
