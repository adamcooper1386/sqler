#!/bin/bash
# Test: Dry-run mode (--dry-run flag)

# Test dry-run with migrate (no database changes)
test_name "dry-run migrate shows pending migrations without applying"
clean_test_state
sqler_cmd create-db >/dev/null 2>&1

output=$(sqler_output --dry-run migrate)

# Should show DRY-RUN indicator
if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "Output contains [DRY-RUN] indicator"
else
    fail "Output should contain [DRY-RUN] indicator"
fi

# Should show files that would be executed
if echo "$output" | grep -q "Would execute"; then
    pass "Output shows 'Would execute' message"
else
    fail "Output should show 'Would execute' message"
fi

# Verify no migrations were actually applied
result=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations;")
if [ "$result" = "0" ]; then
    pass "No migrations were applied (dry-run worked)"
else
    fail "Migrations were applied during dry-run (should not happen)"
fi

# Verify no tables were created
result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_schema = 'public' AND table_name = 'users');")
if [ "$result" = "f" ]; then
    pass "No tables created during dry-run"
else
    fail "Tables were created during dry-run (should not happen)"
fi

# Test dry-run verbose shows SQL statements
test_name "dry-run with verbose shows SQL statements"
output=$(sqler_output --dry-run -v migrate)

# Should show SQL statement markers
if echo "$output" | grep -q "Statement"; then
    pass "Verbose dry-run shows SQL statement markers"
else
    fail "Verbose dry-run should show SQL statement markers"
fi

# Test dry-run with seed
test_name "dry-run seed shows files without executing"
sqler_cmd migrate >/dev/null 2>&1

output=$(sqler_output --dry-run seed)

if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "Seed dry-run shows [DRY-RUN] indicator"
else
    fail "Seed dry-run should show [DRY-RUN] indicator"
fi

# Verify no data was inserted
result=$(psql_query "SELECT COUNT(*) FROM users;")
if [ "$result" = "0" ]; then
    pass "No seed data inserted during dry-run"
else
    fail "Seed data was inserted during dry-run (should not happen)"
fi

# Test dry-run with create-db (no connection needed for dry-run)
test_name "dry-run create-db shows SQL without executing"
clean_test_state

output=$(sqler_output --dry-run create-db)

if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "create-db dry-run shows [DRY-RUN] indicator"
else
    fail "create-db dry-run should show [DRY-RUN] indicator"
fi

# Verify database was not created
if ! database_exists "sqler_test_db"; then
    pass "Database not created during dry-run"
else
    fail "Database was created during dry-run (should not happen)"
fi

# Test dry-run with drop-db
test_name "dry-run drop-db shows SQL without executing"
sqler_cmd create-db >/dev/null 2>&1

output=$(sqler_output --dry-run drop-db)

if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "drop-db dry-run shows [DRY-RUN] indicator"
else
    fail "drop-db dry-run should show [DRY-RUN] indicator"
fi

# Verify database still exists
if database_exists "sqler_test_db"; then
    pass "Database not dropped during dry-run"
else
    fail "Database was dropped during dry-run (should not happen)"
fi

# Test dry-run with query
test_name "dry-run query shows SQL without executing"
sqler_cmd migrate >/dev/null 2>&1
sqler_cmd seed >/dev/null 2>&1

output=$(sqler_output --dry-run query "DELETE FROM users;")

if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "query dry-run shows [DRY-RUN] indicator"
else
    fail "query dry-run should show [DRY-RUN] indicator"
fi

# Verify data still exists
result=$(psql_query "SELECT COUNT(*) FROM users;")
if [ "$result" -gt "0" ]; then
    pass "Data preserved during query dry-run"
else
    fail "Data was deleted during dry-run (should not happen)"
fi

# Test dry-run verbose query shows full SQL
test_name "dry-run query -v shows full SQL"
output=$(sqler_output --dry-run -v query "SELECT * FROM users; DELETE FROM users;")

if echo "$output" | grep -q "SELECT"; then
    pass "Verbose dry-run shows SELECT statement"
else
    fail "Verbose dry-run should show SELECT statement"
fi

if echo "$output" | grep -q "DELETE"; then
    pass "Verbose dry-run shows DELETE statement"
else
    fail "Verbose dry-run should show DELETE statement"
fi

# Test --force and --dry-run cannot be combined
test_name "force and dry-run are mutually exclusive"
# Use || true to prevent set -e from exiting on non-zero
output=$(sqler_output --dry-run migrate --force 01 2>&1) || true

if echo "$output" | grep -q "cannot be used together"; then
    pass "--force and --dry-run properly rejected"
else
    fail "--force and --dry-run should be rejected with appropriate error"
fi

# Test dry-run with clean-db
test_name "dry-run clean-db preserves tables"
output=$(sqler_output --dry-run clean-db)

if echo "$output" | grep -q "\[DRY-RUN\]"; then
    pass "clean-db dry-run shows [DRY-RUN] indicator"
else
    fail "clean-db dry-run should show [DRY-RUN] indicator"
fi

# Verify tables still exist
result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_schema = 'public' AND table_name = 'users');")
if [ "$result" = "t" ]; then
    pass "Tables preserved during clean-db dry-run"
else
    fail "Tables were dropped during dry-run (should not happen)"
fi
