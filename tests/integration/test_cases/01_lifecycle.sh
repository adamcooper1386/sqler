#!/bin/bash
# Test: Database lifecycle commands (create-db, drop-db, recreate-db, clean-db)

# Test create-db
test_name "create-db creates database and user"
clean_test_state
sqler_cmd create-db >/dev/null 2>&1

if database_exists "sqler_test_db"; then
    pass "Database 'sqler_test_db' created"
else
    fail "Database 'sqler_test_db' not created"
fi

if role_exists "sqler_test"; then
    pass "Role 'sqler_test' created"
else
    fail "Role 'sqler_test' not created"
fi

# Test drop-db
test_name "drop-db removes database and user"
sqler_cmd drop-db >/dev/null 2>&1

if ! database_exists "sqler_test_db"; then
    pass "Database 'sqler_test_db' dropped"
else
    fail "Database 'sqler_test_db' still exists"
fi

if ! role_exists "sqler_test"; then
    pass "Role 'sqler_test' dropped"
else
    fail "Role 'sqler_test' still exists"
fi

# Test recreate-db (idempotent)
test_name "recreate-db works on non-existent database"
sqler_cmd recreate-db >/dev/null 2>&1

if database_exists "sqler_test_db"; then
    pass "recreate-db created database from scratch"
else
    fail "recreate-db failed to create database"
fi

test_name "recreate-db works on existing database"
# Add some data
sqler_cmd migrate >/dev/null 2>&1
psql_query "INSERT INTO users (email, name) VALUES ('test@test.com', 'Test');" >/dev/null

# Recreate should drop and create fresh
sqler_cmd recreate-db >/dev/null 2>&1

if database_exists "sqler_test_db"; then
    pass "recreate-db recreated database"
else
    fail "recreate-db failed"
fi

# Verify tables don't exist (fresh database)
result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_name = 'users');")
if [ "$result" = "f" ]; then
    pass "recreate-db creates fresh database (no old tables)"
else
    fail "recreate-db did not create fresh database"
fi

# Test clean-db
test_name "clean-db drops tables but preserves database"
sqler_cmd migrate >/dev/null 2>&1
psql_query "INSERT INTO users (email, name) VALUES ('test@test.com', 'Test');" >/dev/null

sqler_cmd clean-db >/dev/null 2>&1

if database_exists "sqler_test_db"; then
    pass "clean-db preserved database"
else
    fail "clean-db dropped the database"
fi

result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_schema = 'public' AND table_name = 'users');")
if [ "$result" = "f" ]; then
    pass "clean-db dropped tables"
else
    fail "clean-db did not drop tables"
fi
