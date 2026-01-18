# Product Requirements Document

## Overview

sqler is a Rust CLI tool for managing PostgreSQL (and eventually SQLite) database lifecycles through direct SQL file execution.

## Current Features (v4.0.0)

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
- Automatic environment detection from connection URL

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

- `--sql-dir <path>` or `SQLER_DIR` env var for custom SQL location
- `--verbose` for detailed logging

## Planned Features

### P0: Critical Path

1. **Generalized Environment Variables**
   - Replace `DO_KAPI_DATABASE_URL` / `DEV_KAPI_DATABASE_URL` with standard `DATABASE_URL`
   - Support `ROOT_DATABASE_URL` for admin operations (or fall back to DATABASE_URL)
   - Maintain backwards compatibility during transition

### P1: High Priority

2. **SQLite Support**
   - Add SQLite feature flag to sqlx dependency
   - Detect database type from connection string
   - Handle SQLite-specific syntax differences
   - Single-file database support (no create-db/drop-db needed)

3. **Rollback Support**
   - Convention: `migrations/01-create-users.up.sql` + `01-create-users.down.sql`
   - `migrate down` runs most recent down migration
   - `migrate down <n>` rolls back n migrations
   - `migrate down --to <pattern>` rolls back to specific point

### P2: Nice to Have

4. **Init Command**
   - `sqler init` scaffolds directory structure
   - Creates `sql/migrations/`, `sql/seeds/`
   - Generates template `00-create-db.sql`, `00-drop-db.sql`

5. **Dry Run Mode**
   - `--dry-run` flag to preview operations
   - Shows which files would be executed

6. **Transaction Wrapping**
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

### Current (v4.0.0)
- `DO_KAPI_DATABASE_URL` - Production app database
- `DEV_KAPI_DATABASE_URL` - Development app database
- `DO_DATABASE_URL` - Production root database
- `DEV_POSTGRES_URL` - Development root database
- `SQLER_DIR` - Override SQL files location

### Planned (v5.0.0)
- `DATABASE_URL` - Primary database connection
- `ROOT_DATABASE_URL` - Admin connection (optional, defaults to DATABASE_URL)
- `SQLER_DIR` - Override SQL files location
