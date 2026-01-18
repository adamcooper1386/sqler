# Mission

**sqler** is a personal, opinionated SQL database management CLI tool built for developers who want full control over their database lifecycle without the overhead of heavy ORMs or complex migration frameworks.

## Core Philosophy

1. **Developer Ownership** - A tool you fully control, understand, and can modify to behave exactly as you need
2. **Minimal Dependencies** - Lean dependency tree; rely on proven crates (sqlx, clap, tokio) without bloat
3. **SQL-First** - Work directly with SQL files, not DSLs or code-generated schemas
4. **Convention Over Configuration** - Sensible defaults with predictable file organization patterns
5. **Environment Awareness** - First-class support for dev/staging/prod workflows through file naming conventions

## What sqler Is

- A unified CLI for the complete database lifecycle: create, drop, migrate, seed, query
- A tool that respects complex SQL syntax (dollar-quotes, multi-statement files, comments)
- An environment-aware executor that filters files by dev/prod context
- A recursive file discovery system that organizes SQL by logical groupings

## What sqler Is Not

- Not an ORM - you write SQL
- Not a schema diffing tool - you manage migrations manually
- Not a query builder - direct SQL execution only
- Not a GUI - terminal-first workflow

## Success Criteria

sqler succeeds when:
- Running migrations feels as simple as `sqler migrate`
- Environment-specific seeding "just works" based on file naming
- The tool stays out of your way and does exactly what you expect
- You never have to fight the tool to accomplish a database task
- Deployments are safe: concurrent runs don't corrupt state, failures are clear and recoverable
