# Product Requirements Document

## Overview

sqler is a Rust CLI tool for managing PostgreSQL (and eventually SQLite) database lifecycles through direct SQL file execution.

## Current Features (v5.0.0)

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
| `migrate --force <pattern>` | Re-run a specific migration (even if already applied) |

**Features:**
- **Migration Tracking**: Tracks applied migrations in `_sqler_migrations` table
- Stores filename, SHA-256 checksum, and applied timestamp
- Skips already-applied migrations (idempotent)
- Detects modified migrations (warns if file changed after applying)
- Recursive directory scanning (supports subdirectories)
- Pattern matching: `01`, `01-create`, `create-schema.sql` all work
- Alphabetical ordering ensures consistent execution
- Skips `old/`, `backup/`, `archive/` directories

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

### Dry Run Mode

The `--dry-run` flag allows previewing operations without executing them:

- Shows which files would be executed
- With `--verbose`, displays the actual SQL statements that would be sent to the database
- Works with all commands: `migrate`, `seed`, `create-db`, `drop-db`, `clean-db`, `set-permissions`, `query`, `query-file`
- For `migrate`, connects to database to check tracking status but does not execute migrations
- Cannot be combined with `--force`

## Planned Features

### P1: High Priority

1. **SQLite Support**
   - Add SQLite feature flag to sqlx dependency
   - Detect database type from connection string
   - Handle SQLite-specific syntax differences
   - Single-file database support (no create-db/drop-db needed)

2. **Rollback Support**
   - Convention: `migrations/01-create-users.up.sql` + `01-create-users.down.sql`
   - `migrate down` runs most recent down migration
   - `migrate down <n>` rolls back n migrations
   - `migrate down --to <pattern>` rolls back to specific point

### P2: Nice to Have

3. **Init Command**
   - `sqler init` scaffolds directory structure
   - Creates `sql/migrations/`, `sql/seeds/`
   - Generates template `00-create-db.sql`, `00-drop-db.sql`

4. **Transaction Wrapping**
   - `migrate --transaction` wraps all migrations in single transaction
   - Automatic rollback on failure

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
│   │   ├── 01-create-schema.sql
│   │   ├── 02-add-users.sql
│   │   └── features/
│   │       └── 03-add-billing.sql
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
