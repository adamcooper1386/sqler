# Technical Overview

## Architecture

sqler follows a modular architecture with clear separation of concerns:

```
src/
├── main.rs          # Entry point, CLI dispatch
├── lib.rs           # Public API re-exports
├── cli.rs           # Clap command definitions
├── connection.rs    # Database connection management
├── file_utils.rs    # SQL file discovery and filtering
├── parser.rs        # SQL statement splitting
└── operations/
    ├── mod.rs       # Module exports
    ├── common.rs    # Shared execution logic
    ├── database.rs  # create/drop/clean/recreate/permissions
    ├── migration.rs # Migration execution with tracking
    ├── query.rs     # Raw query execution
    ├── seed.rs      # Seed file execution
    └── tracking.rs  # Migration tracking table operations
```

## Key Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| sqlx | 0.8.2 | Async PostgreSQL driver with connection pooling |
| tokio | 1.0 | Async runtime |
| clap | 4.5 | CLI argument parsing with derive macros |
| tracing | 0.1 | Structured logging |
| anyhow | 1.0 | Error handling with context |
| url | 2.5 | Database URL parsing |
| sha2 | 0.10 | SHA-256 checksums for migration tracking |

### sqlx Features
- `runtime-tokio-rustls` - Tokio runtime with rustls TLS
- `postgres` - PostgreSQL support
- `chrono` - Date/time type support
- `uuid` - UUID type support

## Core Components

### Connection Management (`connection.rs`)

Two connection types:
1. **App Connection** - Uses `DATABASE_URL` (via CLI or env var), connects as application user
2. **Root Connection** - Uses `ROOT_DATABASE_URL` (falls back to `DATABASE_URL`), connects as admin for DDL

Connection URLs are passed from CLI/env to operations via `main.rs`. Connection pooling via `PgPoolOptions` with configurable max connections.

**Security:** Passwords are masked in all log output via `mask_password()`.

### SQL Parser (`parser.rs`)

Custom state-machine parser that correctly handles:
- Dollar-quoted strings (`$$...$$`, `$BODY$...$BODY$`)
- Single-quoted strings with escaped quotes (`'it''s'`)
- SQL line comments (`-- comment`)
- Block comments (`/* comment */`)
- Multi-statement files

This is critical for PostgreSQL function definitions which contain semicolons inside function bodies.

### File Discovery (`file_utils.rs`)

**Directory Resolution:**
1. Check `--sql-dir` CLI arg or `SQLER_DIR` env var
2. Check if already in `sql/sql` directory
3. Look for `sql/sql` from current directory
4. Walk up parent directories looking for `sql/sql`

**Pattern Matching:**
- Exact filename: `01-create-schema.sql`
- Number prefix: `01` matches `01-create-schema.sql`
- Name without extension: `create-schema`
- Partial matches with disambiguation

**Environment Filtering:**
- Parses environment from filename: `seed-dev.sql` → `dev`
- Supports: `dev`, `test`, `staging`, `prod`, `production`, `local`
- Files without environment suffix always included
- Environment-specific files only run when filter matches

### Operations

**Database Lifecycle (`database.rs`):**
- `create_db` - Executes `00-create-db.sql` via root connection
- `drop_db` - Executes `00-drop-db.sql` via root connection
- `recreate_db` - Drop (ignoring errors) + create
- `clean_db` - Executes `00-drop-all.sql` via app connection
- `set_permissions` - Executes `permissions.sql` via root connection

**Migrations (`migration.rs`):**
- Discovers files recursively in `migrations/` directory
- Automatically excludes `.down.sql` files from forward migration
- Skips `old/`, `backup/`, `archive/` subdirectories
- Executes in alphabetical order (path-based sorting)
- Uses app connection
- **Tracks applied migrations** via `_sqler_migrations` table
- Skips already-applied migrations (idempotent execution)
- Detects modified migrations via SHA-256 checksum comparison
- `--status` flag shows migration state and rollback availability
- `--check` performs fail-closed verification without mutating the database:
  1. Resolves and scans the forward migration files using normal migration discovery
  2. Connects with the configured connection and statement timeouts
  3. Probes table existence with `SELECT to_regclass('_sqler_migrations') IS NOT NULL`
  4. Reads ledger rows only when the table exists
  5. Classifies disk-only files as `pending`, checksum matches as `applied`, checksum mismatches as `modified`, and ledger-only rows as `missing`
  6. Passes only when the table exists and every entry is `applied`
- Check mode does not call tracking-table creation, acquire an advisory lock, or execute database writes
- Check output supports human classification lines and a single structured JSON document with all four summary counts
- `--force` flag re-runs specific migration and updates checksum
- `--transaction` flag wraps all pending migrations in single transaction
- **Rollback support** via `migrate down` command:
  - Looks for `.down.sql` file matching each migration
  - Rolls back in reverse application order (most recent first)
  - Deletes tracking record after successful rollback
  - Supports `migrate down`, `migrate down N`, `migrate down --to <pattern>`
- **Transaction mode** via `--transaction` flag:
  - Wraps all pending migrations in a single database transaction
  - On failure, automatically rolls back all changes (all-or-nothing)
  - Cannot be combined with `--force`

**Migration Tracking (`tracking.rs`):**
- Manages `_sqler_migrations` table (auto-created on first run)
- Table schema: `id`, `filename` (unique), `checksum`, `applied_at`
- `filename` stores relative path from migrations directory
- `checksum` is SHA-256 hex of raw file bytes
- Functions: `ensure_tracking_table`, `get_applied_migrations`, `get_applied_migrations_ordered`, `record_migration`, `record_migration_in_transaction`, `update_migration_checksum`, `delete_migration_record`

**Seeds (`seed.rs`):**
- Discovers files in `seeds/` directory (non-recursive currently)
- Applies environment filtering based on detected environment
- Gracefully handles duplicate key errors (logs warning, continues)
- Uses app connection

**Query Execution (`query.rs`):**
- Splits input into statements
- Detects SELECT/WITH/TABLE/VALUES as read queries
- Read queries: fetch and display results
- Write queries: execute and report rows affected

## Error Handling

Uses `anyhow::Result` throughout for ergonomic error propagation with context.

Process exit codes distinguish execution (1), connection (2), lock contention
(3), migration drift (4), and timeout (5). Migration drift includes modified
migrations during normal operation and any `pending`, `modified`, or `missing`
classification reported by `migrate --check`; an absent tracking table is also
drift.

On database errors:
1. Log connection diagnostics (env vars, masked URLs)
2. Include truncated SQL in error message
3. Propagate error with full context chain

## Logging

Uses `tracing` with levels:
- `info` - User-facing status messages
- `debug` - Detailed execution flow (enabled with `--verbose`)
- `trace` - SQL statements and sensitive data (env-filter controlled)
- `warn` - Non-fatal issues (duplicate keys, missing optional files)
- `error` - Fatal errors before panic/return

## Testing

- Unit tests in each module using `#[cfg(test)]`
- `tempfile` crate for filesystem tests
- `serial_test` for tests that modify environment variables
- Integration tests in `tests/integration/` against real PostgreSQL

## Future Architecture Considerations

### CD/Deployment Reliability (P1)

**Current Gaps:**
- No concurrency protection - parallel `migrate` runs can race
- No timeouts - long-running migrations can hang indefinitely
- Single exit code - can't distinguish connection vs execution errors
- Human-readable output only - harder to parse in CI/CD scripts

**Planned Implementation:**

1. **Advisory Locking** (`tracking.rs`)
   - Use `pg_advisory_lock(hash)` with consistent lock ID (e.g., hash of database name)
   - Acquire before reading migration status, release after completion
   - `pg_try_advisory_lock()` with timeout for non-blocking check
   - Lock automatically released on connection close (safety net)

2. **Timeouts** (`connection.rs`, `common.rs`)
   - Connection timeout via `PgPoolOptions::connect_timeout()`
   - Statement timeout via `SET statement_timeout = X` per connection
   - Overall timeout via `tokio::time::timeout()` wrapper

3. **JSON Output** (`cli.rs`, operations)
   - Global `--json` flag parsed in CLI
   - Structured output type with serde serialization
   - Consistent schema: `{"status": "ok|error", "migrations": [...], "error": {...}}`

4. **Distinct Exit Codes** (`main.rs`)
   - Define error enum with exit code mapping
   - Catch specific error types and map to codes
   - Document exit codes in `--help` output

### SQLite Support (Deprioritized)

Abstract database operations behind trait:
```rust
pub trait Database {
    async fn connect(url: &str) -> Result<Self>;
    async fn execute(&self, sql: &str) -> Result<u64>;
    async fn fetch_all(&self, sql: &str) -> Result<Vec<Row>>;
}
```

Detect backend from URL scheme:
- `postgres://` or `postgresql://` → PostgreSQL
- `sqlite://` or file path → SQLite
