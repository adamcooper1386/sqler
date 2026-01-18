#!/bin/bash
# Test: Query execution commands

# Setup: fresh database with migrations and seeds
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1
sqler_cmd seed >/dev/null 2>&1

# Test query with SELECT
test_name "query executes SELECT and returns results"
output=$(sqler_output query "SELECT email FROM users WHERE email = 'admin@example.com';")

if echo "$output" | grep -q "admin@example.com"; then
    pass "SELECT query returned data"
else
    fail "SELECT query did not return expected data"
    echo "Output was: $output"
fi

# Test query with INSERT
test_name "query executes INSERT and reports rows affected"
output=$(sqler_output query "INSERT INTO users (email, name) VALUES ('query-test@test.com', 'Query Test');")

# Check the insert worked
result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'query-test@test.com';")
if [ "$result" = "1" ]; then
    pass "INSERT query executed successfully"
else
    fail "INSERT query did not execute"
fi

# Test multi-statement query
test_name "query handles multiple statements"
output=$(sqler_output query "INSERT INTO users (email, name) VALUES ('multi1@test.com', 'Multi 1'); INSERT INTO users (email, name) VALUES ('multi2@test.com', 'Multi 2');")

result=$(psql_query "SELECT COUNT(*) FROM users WHERE email LIKE 'multi%@test.com';")
if [ "$result" = "2" ]; then
    pass "Multi-statement query executed both statements"
else
    fail "Multi-statement query failed (found $result rows)"
fi

# Test query-file
test_name "query-file executes SQL from file"

# Create a temp SQL file
TEMP_SQL=$(mktemp)
echo "SELECT COUNT(*) as user_count FROM users;" > "$TEMP_SQL"

output=$(sqler_output query-file "$TEMP_SQL")
rm -f "$TEMP_SQL"

if echo "$output" | grep -qE "[0-9]+"; then
    pass "query-file executed and returned results"
else
    fail "query-file did not return expected results"
fi

# Test query with UPDATE
test_name "query executes UPDATE"
sqler_cmd query "UPDATE users SET name = 'Updated Admin' WHERE email = 'admin@example.com';" >/dev/null 2>&1

result=$(psql_query "SELECT name FROM users WHERE email = 'admin@example.com';")
if [ "$result" = "Updated Admin" ]; then
    pass "UPDATE query executed correctly"
else
    fail "UPDATE query did not work (name is '$result')"
fi

# Test query with DELETE
test_name "query executes DELETE"
sqler_cmd query "DELETE FROM users WHERE email = 'query-test@test.com';" >/dev/null 2>&1

result=$(psql_query "SELECT COUNT(*) FROM users WHERE email = 'query-test@test.com';")
if [ "$result" = "0" ]; then
    pass "DELETE query executed correctly"
else
    fail "DELETE query did not work"
fi
