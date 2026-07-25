#!/bin/bash
# Test: read-only migration ledger verification

test_name "migrate --check passes after all migrations are applied"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1
exit_code=0
output=$(sqler_output migrate --check 2>&1) || exit_code=$?
if [ "$exit_code" -eq 0 ] && echo "$output" | grep -q "\[applied"; then
    pass "Check passes and reports applied migrations"
else
    fail "Check failed or omitted applied classifications (exit $exit_code): $output"
fi

test_name "migrate --check detects a pending migration"
setup_fresh_db
TMP_SQL_DIR=$(mktemp -d)
cp -R "$TEST_SQL_DIR/." "$TMP_SQL_DIR/"
"$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate >/dev/null 2>&1
printf '%s\n' 'SELECT 1;' >"$TMP_SQL_DIR/migrations/04-new.sql"
exit_code=0
output=$("$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate --check 2>&1) || exit_code=$?
if [ "$exit_code" -eq 4 ] && echo "$output" | grep -q "\[pending"; then
    pass "Pending migration produces exit code 4"
else
    fail "Expected pending drift exit 4, got $exit_code: $output"
fi
rm -rf "$TMP_SQL_DIR"

test_name "migrate --check detects a modified migration"
setup_fresh_db
TMP_SQL_DIR=$(mktemp -d)
cp -R "$TEST_SQL_DIR/." "$TMP_SQL_DIR/"
"$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate >/dev/null 2>&1
printf '%s\n' '-- changed after application' >>"$TMP_SQL_DIR/migrations/01-create-users.sql"
exit_code=0
output=$("$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate --check 2>&1) || exit_code=$?
if [ "$exit_code" -eq 4 ] &&
    echo "$output" | grep -q "\[modified" &&
    echo "$output" | grep -q "01-create-users.sql"; then
    pass "Modified migration is named and produces exit code 4"
else
    fail "Expected modified drift exit 4, got $exit_code: $output"
fi
rm -rf "$TMP_SQL_DIR"

test_name "migrate --check detects a ledger-only migration"
setup_fresh_db
TMP_SQL_DIR=$(mktemp -d)
cp -R "$TEST_SQL_DIR/." "$TMP_SQL_DIR/"
"$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate >/dev/null 2>&1
psql_query "INSERT INTO _sqler_migrations (filename, checksum) VALUES ('99-removed.sql', 'fake-checksum');" >/dev/null
exit_code=0
output=$("$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate --check 2>&1) || exit_code=$?
if [ "$exit_code" -eq 4 ] &&
    echo "$output" | grep -q "\[missing" &&
    echo "$output" | grep -q "99-removed.sql"; then
    pass "Ledger-only migration is classified missing"
else
    fail "Expected missing drift exit 4, got $exit_code: $output"
fi
rm -rf "$TMP_SQL_DIR"

test_name "migrate --check does not create an absent tracking table"
setup_fresh_db
exit_code=0
output=$(sqler_output migrate --check 2>&1) || exit_code=$?
table_exists=$(psql_query "SELECT to_regclass('_sqler_migrations') IS NOT NULL;")
if [ "$exit_code" -eq 4 ] &&
    echo "$output" | grep -q "_sqler_migrations" &&
    [ "$table_exists" = "f" ]; then
    pass "Absent tracking table remains absent after check"
else
    fail "Check was not read-only for absent table (exit $exit_code, exists $table_exists): $output"
fi

test_name "successful migrate --check JSON has the complete schema"
setup_fresh_db
sqler_cmd migrate >/dev/null 2>&1
exit_code=0
output=$("$SQLER_BIN" --sql-dir "$TEST_SQL_DIR" --json migrate --check 2>/dev/null) || exit_code=$?
doc_count=$(echo "$output" | jq -s 'length' 2>/dev/null)
if [ "$exit_code" -eq 0 ] &&
    [ "$doc_count" = "1" ] &&
    echo "$output" | jq -e '
        .status == "ok" and
        (.migrations | length == 3) and
        (all(.migrations[]; has("filename") and has("state") and has("checksum"))) and
        (.summary.applied == 3) and
        (.summary.pending == 0) and
        (.summary.modified == 0) and
        (.summary.missing == 0) and
        (.summary | [.applied, .pending, .modified, .missing] | all(type == "number"))
    ' >/dev/null 2>&1; then
    pass "Successful check emits one complete JSON document"
else
    fail "Successful check JSON was invalid or incomplete (exit $exit_code): $output"
fi

test_name "drift migrate --check JSON has error and summary"
setup_fresh_db
TMP_SQL_DIR=$(mktemp -d)
cp -R "$TEST_SQL_DIR/." "$TMP_SQL_DIR/"
"$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" migrate >/dev/null 2>&1
printf '%s\n' 'SELECT 1;' >"$TMP_SQL_DIR/migrations/04-new.sql"
exit_code=0
output=$("$SQLER_BIN" --sql-dir "$TMP_SQL_DIR" --json migrate --check 2>/dev/null) || exit_code=$?
doc_count=$(echo "$output" | jq -s 'length' 2>/dev/null)
if [ "$exit_code" -eq 4 ] &&
    [ "$doc_count" = "1" ] &&
    echo "$output" | jq -e '
        .status == "error" and
        .error.code == 4 and
        .error.category == "migration_drift" and
        .summary.applied == 3 and
        .summary.pending == 1 and
        .summary.modified == 0 and
        .summary.missing == 0
    ' >/dev/null 2>&1; then
    pass "Drift check emits one structured error JSON document"
else
    fail "Drift check JSON was invalid or incomplete (exit $exit_code): $output"
fi
rm -rf "$TMP_SQL_DIR"

test_name "migrate --check rejects incompatible flags and down"
conflict_failed=0
for args in \
    "migrate --check --status" \
    "migrate --check --force" \
    "migrate --check --transaction" \
    "migrate --check 01" \
    "--dry-run migrate --check" \
    "migrate --check down"; do
    exit_code=0
    output=$(sqler_output $args 2>&1) || exit_code=$?
    if [ "$exit_code" -eq 0 ] || ! echo "$output" | grep -qi "error"; then
        conflict_failed=1
        fail "Expected '$args' to fail with an error (exit $exit_code): $output"
    fi
done
if [ "$conflict_failed" -eq 0 ]; then
    pass "All incompatible check combinations are rejected"
fi
