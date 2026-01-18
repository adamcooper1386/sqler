# CLAUDE.md

This file provides guidance for Claude Code when working on the sqler project.

## Project Overview

sqler is a Rust CLI tool for managing PostgreSQL (and eventually SQLite) database lifecycles through direct SQL file execution. It emphasizes developer ownership, minimal dependencies, and SQL-first workflows.

## Development Philosophy

**PRD-Driven Development**: All work is guided by product documentation. Claude must understand the product vision before making changes.

## Session Startup Protocol

At the start of every session, Claude MUST:

1. Read all files in `/product/`:
   - `mission.md` - Core philosophy and success criteria
   - `prd.md` - Current features, planned features, and priorities
   - `technical-overview.md` - Architecture and implementation details

2. Check `/product/specs/` for any in-progress feature specifications

3. Review recent git history to understand current state: `git log --oneline -10`

## Development Workflow

For every change, follow this sequence:

### 1. Investigate and Plan
- Understand the requirement from user input and PRD
- Read relevant source files
- Propose a plan before making changes
- For larger features, ask clarifying questions

### 2. Make Changes
- Implement the proposed changes
- Follow existing code patterns and conventions
- Keep changes focused and minimal

### 3. Verify Compilation
```bash
cargo check
```
Fix any errors before proceeding.

### 4. Add Unit Tests
- Add tests for new functionality
- Tests go in the same file under `#[cfg(test)]` module
- Use `tempfile` for filesystem tests
- Use `serial_test` for tests modifying environment variables

### 5. Ensure Quality (Warnings as Errors)
```bash
cargo check 2>&1 | grep -E "^warning:" && echo "FAIL: Warnings found" || echo "OK: No warnings"
cargo test
```
**CRITICAL**: Treat all warnings as errors. Fix every warning before committing.

### 6. Run Integration Tests
```bash
TEST_ROOT_USER=$(whoami) TEST_ROOT_PASSWORD="" ./tests/integration/run_tests.sh
```
**CRITICAL**: Integration tests must pass before committing. These tests exercise the full binary against a real PostgreSQL database and catch issues that unit tests miss.

### 7. Atomic Commits
- Create small, focused commits
- Each commit should be a logical unit of work
- A single feature may require multiple commits
- Use conventional commit messages:
  - `feat:` new features
  - `fix:` bug fixes
  - `refactor:` code restructuring
  - `test:` adding tests
  - `docs:` documentation changes
  - `chore:` maintenance tasks

## Feature Development Process

### Small Changes (< 50 lines)
Follow the standard 6-step workflow above.

### Medium Features (50-200 lines)
1. Document the approach in conversation
2. Break into 2-4 atomic commits
3. Update relevant `/product/*.md` files if behavior changes

### Large Features (Migration Tracking, SQLite Support, Rollbacks)

1. **Create Feature Specification**
   - Create `/product/specs/<feature-name>.md`
   - Include: goals, non-goals, detailed design, migration path, test plan
   - Get user approval before implementation

2. **Update Top-Level Docs**
   - Add summary to `prd.md` linking to spec
   - Update `technical-overview.md` with architecture changes

3. **Implement in Phases**
   - Break into milestone PRs/commits
   - Each phase should be independently functional
   - Document progress in the spec file

4. **Mark Complete**
   - Update spec with completion status
   - Update `prd.md` to move feature from "Planned" to "Current"

## Code Conventions

### File Organization
```
src/
├── main.rs          # Entry point only
├── lib.rs           # Public API
├── cli.rs           # Clap definitions
├── connection.rs    # DB connections
├── file_utils.rs    # File discovery
├── parser.rs        # SQL parsing
└── operations/      # Command implementations
```

### Error Handling
- Use `anyhow::Result` for all fallible functions
- Add context with `.context()` or `anyhow!()` macro
- Log diagnostics before returning errors

### Logging
- `info!` - User-facing status
- `debug!` - Detailed flow (--verbose)
- `trace!` - Sensitive data
- `warn!` - Non-fatal issues
- `error!` - Before returning errors

### Testing

**Unit Tests:**
- Unit tests in same file under `#[cfg(test)]`
- Use descriptive test names: `test_<function>_<scenario>`
- Test both success and failure cases

**Integration Tests:**
- Located in `tests/integration/`
- Test the full binary against a real PostgreSQL database
- Test fixtures (SQL files) are in `tests/integration/fixtures/sql/`

**Integration Test Requirements:**
- **New Features**: Must include integration tests in `tests/integration/test_cases/` that verify CLI flags, environment variables, and observable behavior
- **Bug Fixes**: Must include a regression test that would have caught the bug
- **New Commands**: Add a new test case file (e.g., `07_new_command.sh`)
- **New Flags/Options**: Add tests to existing or new test case file verifying the flag works as documented

Test case files should verify:
1. The feature works with environment variables
2. CLI flags override environment variables when applicable
3. Error cases produce helpful messages
4. Observable output/behavior matches documentation

## Environment Variables

- `DATABASE_URL` - Primary database connection (required)
- `ROOT_DATABASE_URL` - Admin connection for create/drop (optional, falls back to DATABASE_URL)
- `SQLER_ENV` - Environment for seed filtering: dev, prod, staging (default: dev)
- `SQLER_DIR` - SQL files location override

All can be overridden via CLI flags: `--database-url`, `--root-database-url`, `--env`, `--sql-dir`

## Common Commands

```bash
# Development
cargo check           # Fast compilation check
cargo build           # Build debug binary
cargo build --release # Build release binary
cargo test            # Run all tests
cargo test <name>     # Run specific test

# Integration Tests (requires PostgreSQL)
TEST_ROOT_USER=$(whoami) TEST_ROOT_PASSWORD="" ./tests/integration/run_tests.sh
TEST_ROOT_USER=$(whoami) TEST_ROOT_PASSWORD="" ./tests/integration/run_tests.sh -v      # Verbose
TEST_ROOT_USER=$(whoami) TEST_ROOT_PASSWORD="" ./tests/integration/run_tests.sh 02      # Run specific test

# Quality
cargo clippy          # Linting (if added)
cargo fmt             # Format code (if added)

# Running
cargo run -- --help           # Show help
cargo run -- migrate          # Run migrations
cargo run -- -v migrate       # Verbose mode
```

## Documentation Updates

When making changes:

1. **New Commands**: Update `prd.md` command tables
2. **New Config**: Update environment variables section
3. **Architecture Changes**: Update `technical-overview.md`
4. **Breaking Changes**: Note in `prd.md` and consider migration path
5. **Feature Completion**: Move from "Planned" to "Current" in `prd.md`

## Questions to Ask User

Before starting work, consider asking:
- Is this a priority item from the PRD?
- Should this be a new spec document?
- Are there breaking changes to consider?
- What's the testing strategy for this feature?
