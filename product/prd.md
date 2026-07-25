# Product Requirements Document

## Overview

sqler is a Rust CLI tool for managing PostgreSQL (and eventually SQLite) database lifecycles through direct SQL file execution.

## Current Features (v4.1.0)

### Database Lifecycle Commands

| Command | Description |
|---------|-------------|
| `create-db` | Create database and user via `00-create-db.sql` |
| `drop-db` | Drop database and user via `00-drop-db.sql` |
| `recreate-db` | Drop then create (idempotent reset) |
| `clean-db` | Drop all tables/types/sequences, preserve database |
| `set-permissions` | Apply grants via `permissions.sql` |

### Migration System

| Command | Description |
|---------|-------------|
| `migrate` | Run pending migrations from `sql/migrations/` |
| `migrate <pattern>` | Run specific pending migration by number or name |
| `migrate --status` | Show migration status without running |
| `migrate --check` | Fail-closed, read-only verification that migration files and the tracking ledger match exactly |
| `migrate --force <pattern>` | Re-run a specific migration (even if already applied) |
| `migrate --transaction` | Run all migrations in a single transaction (all-or-nothing) |
| `migrate down` | Roll back the most recently applied migration |
| `migrate down <n>` | Roll back the n most recent migrations |
| `migrate down --to <pattern>` | Roll back to a specific migration (exclusive) |

**Features:**
- **Migration Tracking**: Tracks applied migrations in `_sqler_migrations` table
- Stores filename, SHA-256 checksum, and applied timestamp
- Skips already-applied migrations (idempotent)
- Detects modified migrations (warns if file changed after applying)
- Recursive directory scanning (supports subdirectories)
- Pattern matching: `01`, `01-create`, `create-schema.sql` all work
- Alphabetical ordering ensures consistent execution
- Skips `old/`, `backup/`, `archive/` directories
- `migrate --check` classifies every forward migration as `applied`, `pending`, `modified`, or `missing` (a ledger row with no corresponding file)
- Check mode never executes migrations, creates the tracking table, or acquires the advisory lock
- Check mode exits 0 only for an exact match and exits 4 for drift, including an absent tracking table
- `--json migrate --check` returns one document with `status`, `migrations`, `timing`, and numeric `summary.applied`, `summary.pending`, `summary.modified`, and `summary.missing` fields; drift also includes a `migration_drift` error
- `--check` is incompatible with a migration pattern, `--force`, `--status`, `--transaction`, `--dry-run`, and `migrate down`

**Rollback Support:**
- Convention: `.down.sql` files alongside migrations (e.g., `01-users.down.sql`)
- Supports both `.up.sql`/`.down.sql` pairs and plain `.sql` with optional `.down.sql`
- `migrate --status` shows rollback availability for each migration
- Rolled-back migrations are removed from tracking (become "pending" again)
- `--dry-run` shows which migrations would be rolled back

**Transaction Mode:**
- `migrate --transaction` (or `-t`) wraps all pending migrations in a single transaction
- All-or-nothing execution: if any migration fails, all are rolled back
- Cannot be combined with `--force`
- Works with `--dry-run` to preview what would run

### Seeding System

| Command | Description |
|---------|-------------|
| `seed` | Run all applicable seed files |
| `seed <pattern>` | Run specific seed file |

**Features:**
- Environment-aware filtering: `*-dev.sql`, `*-prod.sql` patterns
- Graceful handling of duplicate key errors (re-seeding safe)
- Environment controlled via `--env` flag or `SQLER_ENV` (default: `dev`)

### Query Execution

| Command | Description |
|---------|-------------|
| `query "<sql>"` | Execute raw SQL statement(s) |
| `query-file <path>` | Execute SQL from file |

**Features:**
- Multi-statement support with proper semicolon parsing
- SELECT queries display results
- Non-SELECT queries report rows affected

### SQL Parser

- Handles dollar-quoted strings (`$$`, `$BODY$`)
- Respects single-quoted strings and escaped quotes
- Ignores semicolons in comments
- Strips comment-only statements

### Global Options

| Option | Env Var | Description |
|--------|---------|-------------|
| `--database-url` | `DATABASE_URL` | Primary database connection (required) |
| `--root-database-url` | `ROOT_DATABASE_URL` | Admin connection for create/drop (falls back to DATABASE_URL) |
| `--env` | `SQLER_ENV` | Environment for seed filtering: dev, prod, staging (default: dev) |
| `--sql-dir` | `SQLER_DIR` | Override SQL files location |
| `--verbose` | | Enable detailed logging |
| `--dry-run` | | Preview operations without executing |
| `--json` | | Emit structured JSON for automation |

### Dry Run Mode

The `--dry-run` flag allows previewing operations without executing them:

- Shows which files would be executed
- With `--verbose`, displays the actual SQL statements that would be sent to the database
- Works with all commands: `migrate`, `seed`, `create-db`, `drop-db`, `clean-db`, `set-permissions`, `query`, `query-file`
- For `migrate`, connects to database to check tracking status but does not execute migrations
- Cannot be combined with `--force`

## Planned Features

### P1: CD/Deployment Reliability

1. **Advisory Locking**
   - Acquire PostgreSQL advisory lock before running migrations
   - Prevents concurrent `sqler migrate` from corrupting state
   - Configurable lock timeout (fail fast if another migration is running)
   - `--no-lock` flag to skip locking (for environments where it's not needed)
   - Clear error message when lock acquisition fails

2. **Timeouts**
   - `--timeout` flag for overall migration timeout
   - `--connect-timeout` for database connection timeout
   - Configurable per-statement timeout for long-running DDL
   - Clear error messages distinguishing timeout from other failures

3. **JSON Output**
   - `--json` flag for machine-readable output
   - `migrate --status --json` for parsing in scripts
   - Structured error output for CI/CD log aggregation
   - Include migration names, checksums, timing in output

4. **Distinct Exit Codes**
   - Exit 0: Success
   - Exit 1: Migration execution error (SQL syntax, constraint violation)
   - Exit 2: Connection error (network, auth - may be retryable)
   - Exit 3: Lock contention (another migration running)
   - Exit 4: Migration drift (modified migration, or `--check` found pending, modified, or missing migrations)
   - Exit 5: Overall command timeout

### P2: Nice to Have

5. **Init Command**
   - `sqler init` scaffolds directory structure
   - Creates `sql/migrations/`, `sql/seeds/`
   - Generates template `00-create-db.sql`, `00-drop-db.sql`

### Deprioritized

6. **SQLite Support** (no current use case)
   - Add SQLite feature flag to sqlx dependency
   - Detect database type from connection string
   - Handle SQLite-specific syntax differences
   - Single-file database support (no create-db/drop-db needed)

## Non-Goals

- Schema diffing / automatic migration generation
- ORM functionality
- Query building DSL
- GUI interface
- Cloud-specific features (RDS, Cloud SQL, etc.)

## File System Conventions

```
project/
├── sql/
│   ├── 00-create-db.sql      # Database/user creation (root connection)
│   ├── 00-drop-db.sql        # Database/user deletion (root connection)
│   ├── 00-drop-all.sql       # Clean tables/types (app connection)
│   ├── permissions.sql       # Grants and ownership
│   ├── migrations/
│   │   ├── 01-create-schema.sql       # Forward migration
│   │   ├── 01-create-schema.down.sql  # Rollback (optional)
│   │   ├── 02-add-users.sql
│   │   ├── 02-add-users.down.sql
│   │   └── features/
│   │       ├── 03-add-billing.sql
│   │       └── 03-add-billing.down.sql
│   └── seeds/
│       ├── 01-base-data.sql      # Always runs
│       ├── 02-sample-dev.sql     # Only in dev
│       └── 03-defaults-prod.sql  # Only in prod
```

## Environment Variables

| Variable | Required | Description |
|----------|----------|-------------|
| `DATABASE_URL` | Yes | Primary database connection |
| `ROOT_DATABASE_URL` | No | Admin connection for create/drop (falls back to DATABASE_URL) |
| `SQLER_ENV` | No | Environment for seed filtering: dev, prod, staging (default: dev) |
| `SQLER_DIR` | No | Override SQL files location |

All environment variables can be overridden via CLI arguments (`--database-url`, `--root-database-url`, `--env`, `--sql-dir`).
