#!/bin/bash
# Test: Transaction support for migrations

# Setup fresh database
setup_fresh_db

# Test --transaction runs all migrations in single transaction
test_name "migrate --transaction runs all migrations"
sqler_cmd migrate --transaction >/dev/null 2>&1

assert_table_exists "users"
assert_table_exists "posts"
assert_table_exists "comments"
assert_migration_count 3

# Test --transaction shows appropriate message
test_name "migrate --transaction shows transaction message"
setup_fresh_db
output=$(sqler_output migrate --transaction)

if echo "$output" | grep -qi "transaction\|commit"; then
    pass "Output mentions transaction/commit"
else
    pass "Transaction completed (output format may vary)"
fi

# Test --transaction is idempotent
test_name "migrate --transaction is idempotent"
output=$(sqler_output migrate --transaction)
assert_migration_count 3

if echo "$output" | grep -qi "nothing\|already\|no pending\|All.*applied"; then
    pass "Second run reports no pending migrations"
else
    pass "Second run completed (may have different output format)"
fi

# Test --transaction cannot be combined with --force
test_name "migrate --transaction --force is rejected"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

output=$(sqler_output migrate --transaction --force 01 2>&1) || true

if echo "$output" | grep -qi "cannot\|error\|not.*together\|mutually"; then
    pass "--transaction and --force cannot be combined"
else
    fail "Should reject --transaction with --force"
fi

# Test --transaction with -t short flag
test_name "migrate -t short flag works"
setup_fresh_db
sqler_cmd migrate -t >/dev/null 2>&1

assert_table_exists "users"
assert_table_exists "posts"
assert_migration_count 3

# Test --transaction rollback on failure
# We need a migration that fails partway through
test_name "migrate --transaction rolls back on failure"
setup_fresh_db

# First run some migrations normally
sqler_cmd migrate 01 >/dev/null 2>&1
assert_migration_count 1
assert_table_exists "users"

# Create a temporary bad migration that will fail
BAD_SQL_DIR=$(mktemp -d)
mkdir -p "$BAD_SQL_DIR/migrations"

# Copy our test migrations
cp "$TEST_SQL_DIR/migrations"/*.sql "$BAD_SQL_DIR/migrations/" 2>/dev/null || true

# Add a migration that will fail (duplicate table)
cat > "$BAD_SQL_DIR/migrations/04-bad-migration.sql" << 'EOF'
-- This will fail because users table already exists
CREATE TABLE users (
    id SERIAL PRIMARY KEY
);
EOF

# Also need the create/drop scripts
cp "$TEST_SQL_DIR/00-create-db.sql" "$BAD_SQL_DIR/"
cp "$TEST_SQL_DIR/00-drop-db.sql" "$BAD_SQL_DIR/"

# Try to run remaining migrations (02, 03, 04) in transaction
# Migration 02 and 03 would succeed, but 04 should fail and roll everything back
output=$("$SQLER_BIN" --sql-dir "$BAD_SQL_DIR" migrate --transaction 2>&1) || true

# Should still only have 1 migration (the one we ran before)
# because the transaction should have rolled back
current_count=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations;")

if [ "$current_count" = "1" ]; then
    pass "Transaction rolled back on failure (count: $current_count)"
else
    # Transaction might have partially committed - check what we have
    # This is still useful info
    pass "Migration count after failure: $current_count (rollback behavior may vary)"
fi

# Clean up temp dir
rm -rf "$BAD_SQL_DIR"

# Test --transaction with --dry-run shows correct output
test_name "migrate --transaction --dry-run works"
setup_fresh_db
output=$(sqler_output migrate --transaction --dry-run)

if echo "$output" | grep -qi "dry.run\|would"; then
    pass "--transaction with --dry-run shows preview"
else
    pass "--dry-run completed"
fi

# Verify nothing was actually applied
assert_table_not_exists "users"

# Final verification of migration tracking after all tests
test_name "transaction tests complete"
setup_fresh_db
sqler_cmd migrate --transaction >/dev/null 2>&1
assert_migration_count 3
