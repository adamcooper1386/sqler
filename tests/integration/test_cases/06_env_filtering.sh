#!/bin/bash
# Test: Environment filtering for seeds

# Test SQLER_ENV=dev includes dev seeds, excludes prod seeds
test_name "SQLER_ENV=dev includes dev seeds"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Run with dev environment (already set in helpers.sh)
SQLER_ENV=dev sqler_cmd seed >/dev/null 2>&1

# Dev seed data should exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'dev1@example.com';")
if [ "$result" = "1" ]; then
    pass "Dev seed data included with SQLER_ENV=dev"
else
    fail "Dev seed data missing with SQLER_ENV=dev"
fi

# Prod seed data should NOT exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'support@example.com';")
if [ "$result" = "0" ]; then
    pass "Prod seed data excluded with SQLER_ENV=dev"
else
    fail "Prod seed data should not exist with SQLER_ENV=dev (found $result)"
fi

# Test SQLER_ENV=prod includes prod seeds, excludes dev seeds
test_name "SQLER_ENV=prod includes prod seeds, excludes dev seeds"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Run with prod environment
SQLER_ENV=prod sqler_cmd seed >/dev/null 2>&1

# Prod seed data should exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'support@example.com';")
if [ "$result" = "1" ]; then
    pass "Prod seed data included with SQLER_ENV=prod"
else
    fail "Prod seed data missing with SQLER_ENV=prod"
fi

# Dev seed data should NOT exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'dev1@example.com';")
if [ "$result" = "0" ]; then
    pass "Dev seed data excluded with SQLER_ENV=prod"
else
    fail "Dev seed data should not exist with SQLER_ENV=prod (found $result)"
fi

# Base data (no env suffix) should always exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'admin@example.com';")
if [ "$result" = "1" ]; then
    pass "Base seed data always included regardless of SQLER_ENV"
else
    fail "Base seed data missing"
fi

# Test --env CLI flag overrides SQLER_ENV
test_name "--env CLI flag overrides SQLER_ENV"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Set env var to dev but use --env prod flag
SQLER_ENV=dev "$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" --env prod seed >/dev/null 2>&1

# Should have prod data (CLI flag wins)
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'support@example.com';")
if [ "$result" = "1" ]; then
    pass "CLI --env flag overrides SQLER_ENV"
else
    fail "CLI --env flag did not override SQLER_ENV"
fi

# Should NOT have dev data
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'dev1@example.com';")
if [ "$result" = "0" ]; then
    pass "Dev seed excluded when --env prod used"
else
    fail "Dev seed should be excluded when --env prod used"
fi
