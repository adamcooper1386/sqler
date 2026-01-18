#!/bin/bash
# sqler Integration Test Runner
#
# Usage:
#   ./run_tests.sh           # Run all tests
#   ./run_tests.sh -v        # Run with verbose output
#   ./run_tests.sh 02        # Run specific test (by number prefix)
#
# Environment variables:
#   TEST_DB_HOST       PostgreSQL host (default: localhost)
#   TEST_DB_PORT       PostgreSQL port (default: 5432)
#   TEST_ROOT_USER     Superuser name (default: postgres)
#   TEST_ROOT_PASSWORD Superuser password (default: postgres)

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

# Add common tool paths
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

# Source helpers
source "$SCRIPT_DIR/helpers.sh"

# Parse arguments
VERBOSE=0
TEST_FILTER=""

while [[ $# -gt 0 ]]; do
    case $1 in
        -v|--verbose)
            VERBOSE=1
            shift
            ;;
        -h|--help)
            echo "Usage: $0 [-v|--verbose] [test_filter]"
            echo ""
            echo "Options:"
            echo "  -v, --verbose    Show detailed output"
            echo "  test_filter      Run only tests matching this prefix (e.g., '02')"
            echo ""
            echo "Environment variables:"
            echo "  TEST_DB_HOST       PostgreSQL host (default: localhost)"
            echo "  TEST_DB_PORT       PostgreSQL port (default: 5432)"
            echo "  TEST_ROOT_USER     Superuser name (default: postgres)"
            echo "  TEST_ROOT_PASSWORD Superuser password (default: postgres)"
            exit 0
            ;;
        *)
            TEST_FILTER="$1"
            shift
            ;;
    esac
done

export VERBOSE

echo -e "${BLUE}=== sqler Integration Tests ===${NC}"
echo ""

# Step 1: Build sqler
echo "Building sqler..."
if ! cargo build --release --manifest-path "$PROJECT_ROOT/Cargo.toml" >/dev/null 2>&1; then
    echo -e "${RED}Failed to build sqler${NC}"
    cargo build --release --manifest-path "$PROJECT_ROOT/Cargo.toml"
    exit 1
fi

if [ ! -f "$SQLER_BIN" ]; then
    echo -e "${RED}Binary not found at $SQLER_BIN${NC}"
    exit 1
fi

echo -e "${GREEN}✓${NC} Built sqler"

# Step 2: Check PostgreSQL connection
echo "Checking PostgreSQL connection..."
if ! PGPASSWORD="$TEST_ROOT_PASSWORD" psql -h "$TEST_DB_HOST" -p "$TEST_DB_PORT" -U "$TEST_ROOT_USER" -d "$TEST_ROOT_DB" -c "SELECT 1;" >/dev/null 2>&1; then
    echo -e "${RED}Cannot connect to PostgreSQL${NC}"
    echo ""
    echo "Make sure PostgreSQL is running and accessible:"
    echo "  Host: $TEST_DB_HOST"
    echo "  Port: $TEST_DB_PORT"
    echo "  User: $TEST_ROOT_USER"
    echo ""
    echo "You can configure these with environment variables:"
    echo "  TEST_DB_HOST, TEST_DB_PORT, TEST_ROOT_USER, TEST_ROOT_PASSWORD"
    exit 1
fi
echo -e "${GREEN}✓${NC} PostgreSQL connection OK"

# Step 3: Clean up any leftover test state
echo "Cleaning up previous test state..."
clean_test_state
echo -e "${GREEN}✓${NC} Cleaned up"

# Step 4: Run test cases
TEST_CASES_DIR="$SCRIPT_DIR/test_cases"

if [ ! -d "$TEST_CASES_DIR" ]; then
    echo -e "${YELLOW}No test cases found in $TEST_CASES_DIR${NC}"
    exit 0
fi

for test_file in "$TEST_CASES_DIR"/*.sh; do
    if [ ! -f "$test_file" ]; then
        continue
    fi

    test_basename=$(basename "$test_file")

    # Apply filter if specified
    if [ -n "$TEST_FILTER" ] && [[ ! "$test_basename" =~ ^$TEST_FILTER ]]; then
        continue
    fi

    # Extract test name from filename (e.g., "01_lifecycle.sh" -> "lifecycle")
    test_name=$(echo "$test_basename" | sed 's/^[0-9]*_//' | sed 's/\.sh$//')

    test_section "$test_basename" "$test_name tests"

    # Run the test file
    if ! source "$test_file"; then
        echo -e "${RED}Test file $test_basename had errors${NC}"
    fi
done

# Step 5: Cleanup
echo ""
echo "Cleaning up test database..."
clean_test_state
echo -e "${GREEN}✓${NC} Cleanup complete"

# Step 6: Print summary
print_summary
exit $?
