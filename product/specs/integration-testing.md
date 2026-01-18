# Integration Testing Infrastructure

## Status: In Progress

## Goals

Create an end-to-end integration test suite that exercises the `sqler` binary against a real PostgreSQL database, providing confidence that changes work correctly in real-world scenarios.

## Non-Goals

- Testing against remote/production databases
- Performance benchmarking
- Testing SQLite (future feature)
- CI/CD integration (can be added later)

## Design

### Directory Structure

```
tests/
├── integration/
│   ├── run_tests.sh          # Main test orchestrator
│   ├── fixtures/
│   │   └── sql/
│   │       ├── 00-create-db.sql
│   │       ├── 00-drop-db.sql
│   │       ├── 00-drop-all.sql
│   │       ├── permissions.sql
│   │       ├── migrations/
│   │       │   ├── 01-create-users.sql
│   │       │   ├── 02-add-posts.sql
│   │       │   └── 03-add-comments.sql
│   │       └── seeds/
│   │           ├── 01-base-data.sql
│   │           └── 02-sample-dev.sql
│   └── test_cases/
│       ├── 01_lifecycle.sh       # create-db, drop-db, recreate-db
│       ├── 02_migrations.sh      # migrate, migrate --status, migrate --force
│       ├── 03_seeds.sh           # seed commands
│       ├── 04_queries.sh         # query, query-file
│       └── 05_tracking.sh        # migration tracking verification
```

### Environment Variables

The test suite uses isolated environment variables to avoid conflict with real projects:

```bash
# Test database (app connection)
SQLER_TEST_DATABASE_URL="postgres://sqler_test:sqler_test@localhost:5432/sqler_test_db"

# Root connection for create/drop operations
SQLER_TEST_ROOT_URL="postgres://postgres:postgres@localhost:5432/postgres"
```

The test runner maps these to the expected variables:
- `DEV_KAPI_DATABASE_URL` ← `SQLER_TEST_DATABASE_URL`
- `DEV_POSTGRES_URL` ← `SQLER_TEST_ROOT_URL`

### Test Workflow

1. **Setup Phase**
   - Build the binary in release mode
   - Verify PostgreSQL is accessible
   - Clean up any leftover test database from previous runs

2. **Test Execution**
   - Run each test case script in order
   - Each test case is self-contained
   - Tests use `psql` to verify database state independently

3. **Cleanup Phase**
   - Drop test database and user
   - Report results summary

### Test Case Pattern

Each test case follows this structure:

```bash
#!/bin/bash
set -e

source "$(dirname "$0")/../helpers.sh"

test_name "Migration basic workflow"

# Arrange
sqler_cmd recreate-db

# Act
sqler_cmd migrate

# Assert
assert_table_exists "users"
assert_migration_tracked "01-create-users.sql"
```

### Helper Functions

```bash
# Run sqler with test environment
sqler_cmd() {
    "$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" "$@"
}

# Run psql query and return result
psql_query() {
    PGPASSWORD="$TEST_DB_PASSWORD" psql -h "$TEST_DB_HOST" -U "$TEST_DB_USER" -d "$TEST_DB_NAME" -tAc "$1"
}

# Assert a table exists
assert_table_exists() {
    local table=$1
    local result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_name = '$table');")
    if [ "$result" != "t" ]; then
        fail "Table '$table' does not exist"
    fi
    pass "Table '$table' exists"
}

# Assert migration is tracked
assert_migration_tracked() {
    local filename=$1
    local result=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations WHERE filename = '$filename';")
    if [ "$result" != "1" ]; then
        fail "Migration '$filename' not tracked"
    fi
    pass "Migration '$filename' tracked"
}
```

## Test Cases

### 1. Database Lifecycle (`01_lifecycle.sh`)

- `create-db` creates database and user
- `drop-db` removes database and user
- `recreate-db` works idempotently
- `clean-db` drops tables but keeps database

### 2. Migration Workflow (`02_migrations.sh`)

- `migrate` runs all pending migrations in order
- `migrate --status` shows pending/applied status
- `migrate <pattern>` runs specific migration
- `migrate --force <pattern>` re-runs applied migration
- Modified migration triggers warning
- Migrations in subdirectories are discovered

### 3. Seeding (`03_seeds.sh`)

- `seed` runs all applicable seeds
- Environment filtering works (`*-dev.sql` in dev)
- Duplicate key handling (re-seeding safe)

### 4. Query Execution (`04_queries.sh`)

- `query "SELECT ..."` returns results
- `query "INSERT ..."` reports rows affected
- `query-file` executes from file
- Multi-statement files work

### 5. Migration Tracking (`05_tracking.sh`)

- `_sqler_migrations` table created on first migrate
- Checksums stored correctly
- Already-applied migrations skipped
- Checksum mismatch detected

## Running Tests

### Prerequisites

- PostgreSQL running locally on port 5432
- `postgres` superuser accessible (or configure `SQLER_TEST_ROOT_URL`)
- `psql` available in PATH

### Execution

```bash
# Run all tests
./tests/integration/run_tests.sh

# Run with verbose output
./tests/integration/run_tests.sh -v

# Run specific test
./tests/integration/run_tests.sh 02_migrations
```

### Expected Output

```
=== sqler Integration Tests ===
Building sqler...
Checking PostgreSQL connection...

[01_lifecycle] Database lifecycle tests
  ✓ create-db creates database
  ✓ create-db creates user
  ✓ drop-db removes database
  ✓ recreate-db is idempotent
  ✓ clean-db preserves database

[02_migrations] Migration tests
  ✓ migrate runs all pending
  ✓ migrate --status shows correct state
  ...

=== Results ===
Passed: 24
Failed: 0
```

## Future Enhancements

- GitHub Actions workflow for CI
- Docker-based PostgreSQL for isolation
- Parallel test execution
- Coverage of edge cases (empty directories, malformed SQL, etc.)
