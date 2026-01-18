#!/bin/bash
# Helper functions for sqler integration tests

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Counters
TESTS_PASSED=0
TESTS_FAILED=0
CURRENT_TEST=""

# Get script directory
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TEST_SQL_DIR="$SCRIPT_DIR/fixtures/sql"
SQLER_BIN="$PROJECT_ROOT/target/release/sqler"

# Database configuration
: "${TEST_DB_HOST:=localhost}"
: "${TEST_DB_PORT:=5432}"
: "${TEST_DB_NAME:=sqler_test_db}"
: "${TEST_DB_USER:=sqler_test}"
: "${TEST_DB_PASSWORD:=sqler_test}"
: "${TEST_ROOT_USER:=postgres}"
: "${TEST_ROOT_PASSWORD:=postgres}"
: "${TEST_ROOT_DB:=postgres}"

# Build connection URLs
TEST_APP_URL="postgres://${TEST_DB_USER}:${TEST_DB_PASSWORD}@${TEST_DB_HOST}:${TEST_DB_PORT}/${TEST_DB_NAME}"
TEST_ROOT_URL="postgres://${TEST_ROOT_USER}:${TEST_ROOT_PASSWORD}@${TEST_DB_HOST}:${TEST_DB_PORT}/${TEST_ROOT_DB}"

# Export for sqler
export DATABASE_URL="$TEST_APP_URL"
export ROOT_DATABASE_URL="$TEST_ROOT_URL"
export SQLER_DIR="$TEST_SQL_DIR"
export SQLER_ENV="dev"

# Print a test section header
test_section() {
    echo ""
    echo -e "${BLUE}[$1]${NC} $2"
}

# Print current test name
test_name() {
    CURRENT_TEST="$1"
    if [ "$VERBOSE" = "1" ]; then
        echo -e "  ${YELLOW}→${NC} $1"
    fi
}

# Mark test as passed
pass() {
    local msg="${1:-$CURRENT_TEST}"
    TESTS_PASSED=$((TESTS_PASSED + 1))
    echo -e "  ${GREEN}✓${NC} $msg"
}

# Mark test as failed
fail() {
    local msg="${1:-$CURRENT_TEST}"
    TESTS_FAILED=$((TESTS_FAILED + 1))
    echo -e "  ${RED}✗${NC} $msg"
    if [ -n "$2" ]; then
        echo -e "    ${RED}Error:${NC} $2"
    fi
}

# Run sqler command
sqler_cmd() {
    if [ "$VERBOSE" = "1" ]; then
        "$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" "$@"
    else
        "$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" "$@" 2>&1
    fi
}

# Run sqler command, capturing output
sqler_output() {
    "$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" "$@" 2>&1
}

# Run psql query against test database and return result
psql_query() {
    PGPASSWORD="$TEST_DB_PASSWORD" psql -h "$TEST_DB_HOST" -p "$TEST_DB_PORT" -U "$TEST_DB_USER" -d "$TEST_DB_NAME" -tAc "$1" 2>/dev/null
}

# Run psql query against root database
psql_root() {
    PGPASSWORD="$TEST_ROOT_PASSWORD" psql -h "$TEST_DB_HOST" -p "$TEST_DB_PORT" -U "$TEST_ROOT_USER" -d "$TEST_ROOT_DB" -tAc "$1" 2>/dev/null
}

# Check if database exists
database_exists() {
    local dbname=$1
    local result=$(psql_root "SELECT 1 FROM pg_database WHERE datname = '$dbname';")
    [ "$result" = "1" ]
}

# Check if role exists
role_exists() {
    local rolename=$1
    local result=$(psql_root "SELECT 1 FROM pg_roles WHERE rolname = '$rolename';")
    [ "$result" = "1" ]
}

# Assert table exists in test database
assert_table_exists() {
    local table=$1
    local result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_schema = 'public' AND table_name = '$table');")
    if [ "$result" = "t" ]; then
        pass "Table '$table' exists"
        return 0
    else
        fail "Table '$table' does not exist"
        return 1
    fi
}

# Assert table does not exist
assert_table_not_exists() {
    local table=$1
    local result=$(psql_query "SELECT EXISTS (SELECT FROM information_schema.tables WHERE table_schema = 'public' AND table_name = '$table');")
    if [ "$result" = "f" ]; then
        pass "Table '$table' does not exist (as expected)"
        return 0
    else
        fail "Table '$table' exists (should not)"
        return 1
    fi
}

# Assert migration is tracked
assert_migration_tracked() {
    local filename=$1
    local result=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations WHERE filename = '$filename';")
    if [ "$result" = "1" ]; then
        pass "Migration '$filename' is tracked"
        return 0
    else
        fail "Migration '$filename' not tracked (found $result)"
        return 1
    fi
}

# Assert migration is not tracked (for rollback tests)
assert_migration_not_tracked() {
    local filename=$1
    local result=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations WHERE filename = '$filename';")
    if [ "$result" = "0" ]; then
        pass "Migration '$filename' is not tracked (as expected)"
        return 0
    else
        fail "Migration '$filename' is still tracked (should not be)"
        return 1
    fi
}

# Assert migration count
assert_migration_count() {
    local expected=$1
    local result=$(psql_query "SELECT COUNT(*) FROM _sqler_migrations;")
    if [ "$result" = "$expected" ]; then
        pass "$expected migrations tracked"
        return 0
    else
        fail "Expected $expected migrations, found $result"
        return 1
    fi
}

# Assert row count in table
assert_row_count() {
    local table=$1
    local expected=$2
    local result=$(psql_query "SELECT COUNT(*) FROM $table;")
    if [ "$result" = "$expected" ]; then
        pass "Table '$table' has $expected rows"
        return 0
    else
        fail "Table '$table': expected $expected rows, found $result"
        return 1
    fi
}

# Assert output contains string
assert_output_contains() {
    local output=$1
    local expected=$2
    if echo "$output" | grep -q "$expected"; then
        pass "Output contains '$expected'"
        return 0
    else
        fail "Output does not contain '$expected'"
        return 1
    fi
}

# Assert command succeeds
assert_success() {
    local cmd=$1
    shift
    if $cmd "$@" >/dev/null 2>&1; then
        pass "Command succeeded: $cmd $*"
        return 0
    else
        fail "Command failed: $cmd $*"
        return 1
    fi
}

# Assert command fails
assert_fails() {
    local cmd=$1
    shift
    if ! $cmd "$@" >/dev/null 2>&1; then
        pass "Command failed as expected: $cmd $*"
        return 0
    else
        fail "Command should have failed: $cmd $*"
        return 1
    fi
}

# Clean test database state (drops everything)
clean_test_state() {
    if [ "$VERBOSE" = "1" ]; then
        echo "  Cleaning test state..."
    fi
    sqler_cmd drop-db >/dev/null 2>&1 || true
}

# Setup fresh test database
setup_fresh_db() {
    clean_test_state
    sqler_cmd create-db >/dev/null 2>&1
}

# Print test summary
print_summary() {
    echo ""
    echo -e "${BLUE}=== Results ===${NC}"
    echo -e "Passed: ${GREEN}$TESTS_PASSED${NC}"
    echo -e "Failed: ${RED}$TESTS_FAILED${NC}"

    if [ $TESTS_FAILED -gt 0 ]; then
        return 1
    fi
    return 0
}
