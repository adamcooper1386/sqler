#!/bin/bash
# Test: Seed commands

# Setup: fresh database with migrations
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

# Test seed runs all seed files
test_name "seed runs applicable seed files"
sqler_cmd seed >/dev/null 2>&1

# Check base data was seeded
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email IN ('admin@example.com', 'user@example.com');")
if [ "$result" = "2" ]; then
    pass "Base seed data inserted"
else
    fail "Base seed data missing (found $result users)"
fi

# Dev seeds should also run (our test URL detected as dev)
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email LIKE '%@example.com';")
if [ "$result" -ge "2" ]; then
    pass "Seed files executed"
else
    fail "Seed files may not have run correctly"
fi

# Test seed with pattern
test_name "seed with pattern runs specific file"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

sqler_cmd seed 01 >/dev/null 2>&1

# Only base data should exist
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'admin@example.com';")
if [ "$result" = "1" ]; then
    pass "Specific seed file executed"
else
    fail "Specific seed file did not execute"
fi

# Test re-seeding is safe (ON CONFLICT DO NOTHING)
test_name "re-seeding is safe (handles duplicates)"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

sqler_cmd seed >/dev/null 2>&1
count_before=$(psql_query "SELECT COUNT(*) FROM users;")

# Run seed again
sqler_cmd seed >/dev/null 2>&1
count_after=$(psql_query "SELECT COUNT(*) FROM users;")

if [ "$count_before" = "$count_after" ]; then
    pass "Re-seeding did not create duplicates"
else
    fail "Re-seeding created duplicates ($count_before -> $count_after)"
fi
