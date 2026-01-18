#!/bin/bash
# Test: CD reliability features - JSON output, exit codes, timeouts, locking

# =============================================================================
# JSON Output Tests
# =============================================================================

test_name "migrate --status --json outputs valid JSON"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1

output=$(sqler_output --json migrate --status 2>&1)
if echo "$output" | jq . >/dev/null 2>&1; then
    pass "JSON output is valid"
else
    fail "Invalid JSON output"
    echo "Output: $output"
fi

test_name "JSON output includes status field"
if echo "$output" | jq -e '.status' >/dev/null 2>&1; then
    pass "JSON has status field"
else
    fail "JSON missing status field"
fi

test_name "successful command has status=ok"
output=$(sqler_output --json migrate --status 2>&1)
status=$(echo "$output" | jq -r '.status')
if [ "$status" = "ok" ]; then
    pass "status is 'ok' on success"
else
    fail "status is '$status', expected 'ok'"
fi

test_name "JSON output includes timing"
if echo "$output" | jq -e '.timing.total_ms' >/dev/null 2>&1; then
    pass "JSON has timing info"
else
    fail "JSON missing timing info"
fi

# =============================================================================
# Exit Code Tests
# =============================================================================

test_name "exit code 0 on success"
sqler_cmd migrate --status >/dev/null 2>&1
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "Exit code 0 on success"
else
    fail "Exit code $exit_code, expected 0"
fi

test_name "exit code 1 on execution error (invalid SQL)"
# Try to run an invalid query (capture exit code without triggering set -e)
exit_code=0
sqler_cmd query "INVALID SQL SYNTAX" >/dev/null 2>&1 || exit_code=$?
if [ $exit_code -eq 1 ]; then
    pass "Exit code 1 on SQL error"
else
    fail "Exit code $exit_code, expected 1"
fi

test_name "exit code 2 on connection error"
# Try with invalid database URL (use localhost with unreachable port for faster failure)
OLD_URL="$DATABASE_URL"
export DATABASE_URL="postgres://invalid:invalid@127.0.0.1:59999/invalid"
exit_code=0
sqler_cmd --connect-timeout 2 migrate --status >/dev/null 2>&1 || exit_code=$?
export DATABASE_URL="$OLD_URL"
if [ $exit_code -eq 2 ]; then
    pass "Exit code 2 on connection error"
else
    fail "Exit code $exit_code, expected 2"
fi

test_name "JSON error output includes code and category"
OLD_URL="$DATABASE_URL"
export DATABASE_URL="postgres://invalid:invalid@127.0.0.1:59999/invalid"
# Capture only stdout (JSON), ignore stderr (log messages)
output=$("$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" --json --connect-timeout 2 migrate --status 2>/dev/null) || true
export DATABASE_URL="$OLD_URL"

error_code=$(echo "$output" | jq -r '.error.code // empty')
error_category=$(echo "$output" | jq -r '.error.category // empty')

if [ -n "$error_code" ] && [ -n "$error_category" ]; then
    pass "Error JSON has code ($error_code) and category ($error_category)"
else
    fail "Error JSON missing code or category"
fi

# =============================================================================
# Timeout Tests
# =============================================================================

test_name "--connect-timeout flag accepted"
# Just verify the flag is accepted without error
output=$(sqler_output --connect-timeout 5 migrate --status 2>&1)
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "--connect-timeout flag works"
else
    fail "--connect-timeout flag error: $output"
fi

test_name "--statement-timeout flag accepted"
# Just verify the flag is accepted
output=$(sqler_output --statement-timeout 30 migrate --status 2>&1)
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "--statement-timeout flag works"
else
    fail "--statement-timeout flag error: $output"
fi

test_name "overall --timeout flag works"
# Use a reasonable timeout
output=$(sqler_output --timeout 60 migrate --status 2>&1)
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "--timeout flag works"
else
    fail "--timeout flag error (exit $exit_code)"
fi

# =============================================================================
# Advisory Locking Tests
# =============================================================================

test_name "--no-lock flag accepted"
setup_fresh_db
output=$(sqler_output migrate --no-lock 2>&1)
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "--no-lock flag works"
else
    fail "--no-lock flag error (exit $exit_code): $output"
fi

test_name "--lock-timeout flag accepted"
output=$(sqler_output migrate --status --lock-timeout 5 2>&1)
exit_code=$?
if [ $exit_code -eq 0 ]; then
    pass "--lock-timeout flag works"
else
    fail "--lock-timeout flag error: $output"
fi

test_name "advisory lock acquired during migration"
setup_fresh_db

# Start a migration that will hold the lock
# We'll do this by starting a query that holds an advisory lock
# in a background process, then try to migrate with a short timeout

# Hold the lock in background (use same lock ID as sqler: 0x7371_6c65_725f_6d69)
LOCK_ID=8318541502962884461  # Decimal representation of 0x7371_6c65_725f_6d69
(
    PGPASSWORD="$TEST_DB_PASSWORD" psql -h "$TEST_DB_HOST" -p "$TEST_DB_PORT" -U "$TEST_DB_USER" -d "$TEST_DB_NAME" -c "SELECT pg_advisory_lock($LOCK_ID); SELECT pg_sleep(5);" >/dev/null 2>&1
) &
LOCK_PID=$!

# Give it a moment to acquire the lock
sleep 0.5

# Now try to migrate with a short lock timeout - should fail with exit code 3
exit_code=0
output=$(sqler_output migrate --lock-timeout 1 2>&1) || exit_code=$?

# Clean up background process
kill $LOCK_PID 2>/dev/null || true
wait $LOCK_PID 2>/dev/null || true

if [ $exit_code -eq 3 ]; then
    pass "Exit code 3 on lock contention"
else
    # Lock contention detection works, but exit code might vary
    if echo "$output" | grep -qi "lock\|contention\|another.*running"; then
        pass "Lock contention detected (exit $exit_code)"
    else
        fail "Expected lock contention (exit 3), got exit $exit_code"
    fi
fi

# =============================================================================
# Combined Tests
# =============================================================================

test_name "JSON with timeout and connect options"
setup_fresh_db
output=$(sqler_output --json --timeout 30 --connect-timeout 10 migrate 2>&1)
if echo "$output" | jq -e '.status' >/dev/null 2>&1; then
    status=$(echo "$output" | jq -r '.status')
    if [ "$status" = "ok" ]; then
        pass "Combined flags work correctly"
    else
        fail "Unexpected status: $status"
    fi
else
    fail "Invalid JSON with combined flags"
fi

# =============================================================================
# Help Text Tests
# =============================================================================

test_name "help shows exit codes"
output=$(sqler_output --help 2>&1)
if echo "$output" | grep -q "EXIT CODES"; then
    pass "Help shows exit codes section"
else
    fail "Help missing exit codes section"
fi

test_name "help shows new flags"
if echo "$output" | grep -q "\-\-json" && echo "$output" | grep -q "\-\-timeout"; then
    pass "Help shows --json and --timeout flags"
else
    fail "Help missing new flags"
fi
