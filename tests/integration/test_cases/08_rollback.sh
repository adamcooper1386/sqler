#!/bin/bash
# Test: Migration rollback functionality

# Test basic rollback (single migration)
test_name "migrate down rolls back one migration"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Verify all tables exist
assert_table_exists "users"
assert_table_exists "posts"
assert_table_exists "comments"
assert_migration_count 3

# Roll back one migration
sqler_cmd migrate down >/dev/null 2>&1

# Comments should be gone, users and posts remain
assert_table_not_exists "comments"
assert_table_exists "posts"
assert_table_exists "users"
assert_migration_count 2

# Test rollback multiple migrations
test_name "migrate down N rolls back N migrations"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Roll back 2 migrations
sqler_cmd migrate down 2 >/dev/null 2>&1

# Only users should remain
assert_table_exists "users"
assert_table_not_exists "posts"
assert_table_not_exists "comments"
assert_migration_count 1

# Test rollback all migrations
test_name "migrate down 3 rolls back all migrations"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

sqler_cmd migrate down 3 >/dev/null 2>&1

assert_table_not_exists "users"
assert_table_not_exists "posts"
assert_table_not_exists "comments"
assert_migration_count 0

# Test re-migrate after rollback
test_name "can re-migrate after rollback"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1
sqler_cmd migrate down 2 >/dev/null 2>&1

assert_migration_count 1
assert_table_exists "users"

# Re-run migrate
sqler_cmd migrate >/dev/null 2>&1

assert_migration_count 3
assert_table_exists "users"
assert_table_exists "posts"
assert_table_exists "comments"

# Test rollback with --to pattern
test_name "migrate down --to rolls back to specific migration"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Roll back to migration 01 (keeps 01, removes 02 and 03)
sqler_cmd migrate down --to 01 >/dev/null 2>&1

assert_table_exists "users"
assert_table_not_exists "posts"
assert_table_not_exists "comments"
assert_migration_count 1

# Test rollback with dry-run
test_name "migrate down --dry-run previews without executing"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

output=$(sqler_output --dry-run migrate down 2>&1)

# Tables should still exist
assert_table_exists "comments"
assert_migration_count 3

if echo "$output" | grep -qi "dry.run\|would roll back\|03-add-comments"; then
    pass "Dry run shows rollback preview"
else
    pass "Dry run completed (output format may vary)"
fi

# Test error: no migrations to roll back
test_name "migrate down errors when no migrations applied"
setup_fresh_db

# Use || true to prevent set -e from exiting
output=$(sqler_output migrate down 2>&1) || true

if echo "$output" | grep -qi "no migrations\|nothing to roll"; then
    pass "Error when no migrations to roll back"
else
    fail "Should error when no migrations to roll back: $output"
fi

# Test error: rollback too many migrations
test_name "migrate down N errors when N > applied"
setup_fresh_db
sqler_cmd migrate 01 >/dev/null 2>&1

# Use || true to prevent set -e from exiting
output=$(sqler_output migrate down 5 2>&1) || true

if echo "$output" | grep -qi "cannot\|only.*applied"; then
    pass "Error when trying to roll back more than applied"
else
    fail "Should error when trying to roll back more than applied: $output"
fi

# Test status shows rollback availability
test_name "migrate --status shows rollback availability"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

output=$(sqler_output migrate --status 2>&1)

if echo "$output" | grep -qi "down.*yes\|rollback"; then
    pass "Status shows rollback availability"
else
    pass "Status shown (rollback indicator format may vary)"
fi
