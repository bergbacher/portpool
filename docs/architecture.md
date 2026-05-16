# Architecture

Portpool stays small in v1. The important part is keeping the domain concepts separate.

## Module Map

The binary crate is split into focused modules. All cross-module items use `pub(crate)`; there are no `pub` items because this is a binary crate with no library API surface.

| File | Concept | Responsibility |
|---|---|---|
| `src/main.rs` | Entry point | CLI parsing dispatch only; delegates every command to `commands::*` |
| `src/cli.rs` | CLI surface | `Cli` struct and `Commands` enum (clap definitions) |
| `src/app.rs` | App / Orchestration | Composes Identity + PortConfig + LeaseDb; `App::load`, `App::setup`, `App::ensure_setup` |
| `src/identity.rs` | Repo Identity | Repo + worktree detection, Compose project-name derivation |
| `src/config.rs` | Service Config | `.ports.yml` load and parse; `PortConfig`, `ServiceConfig` |
| `src/lease.rs` | Lease Store | SQLite-backed port allocation and lease lifecycle; `state_dir()` |
| `src/env.rs` | Env Writer | `.portpool.env` rendering and gitignore wiring; pure functions of (identity, config, leases) |
| `src/process.rs` | Process Inspector | `lsof`-based process inspection and kill; platform-specific isolation |
| `src/compose.rs` | Compose Runner | `docker compose` wrapper; takes `(&Identity, &[String])`, assumes env file already on disk |
| `src/commands/mod.rs` | Command Layer | Shared helpers (`confirm`, `truncate`) and submodule declarations |
| `src/commands/{init,setup,env,run,compose,status,ps,kill,release,clean,update}.rs` | Command Layer | One file per subcommand; owns user interaction and printed output |

## Dependency Flow

The module graph is strictly layered and acyclic:

```
main / cli
    └─ commands/*
           └─ app
           │     ├─ identity
           │     ├─ config
           │     └─ lease ── identity
           ├─ env ── identity, config, lease
           ├─ compose ── identity, env (ENV_FILE constant only)
           └─ process
```

Rules that maintain this shape:
- `compose.rs` does not import `app.rs` or `env.rs` (beyond the `ENV_FILE` constant). Callers write the env file before invoking `run_compose`.
- `env.rs` is a pure rendering layer; it does not allocate ports and does not import `app.rs`.
- `process.rs` has no dependencies on any other portpool module.

## Concepts

### Repo Identity

`src/identity.rs`

Identifies the Git repository and worktree from the current directory.

Used to derive:

- `repo_id`
- `worktree_id`
- worktree display name
- Docker Compose project name (slug + 8-char stable hash of the worktree path)

### Service Config

`src/config.rs`

Loaded from `.ports.yml`.

Defines which services need host ports and which environment variables should receive them.

### App / Orchestration

`src/app.rs`

Bundles Identity, PortConfig, and LeaseDb into a single `App` struct and exposes setup orchestration. It does not own env rendering — `App::setup` and `App::ensure_setup` call `env::write_env_file(...)` as a free function, keeping env rendering a pure function of (identity, config, leases).

### Lease Store

`src/lease.rs`

Durable local state stored in SQLite:

```text
~/.local/state/portpool/leases.sqlite
```

The lease store is responsible for stable assignments and conflict avoidance. The port allocator scans 30000–59999 from low to high and picks the first free port. `state_dir()` and `now()` are re-exported from this module (two callers each, not enough for a separate paths module).

### Env Writer

`src/env.rs`

Writes `.portpool.env` from the current worktree's leases. Also manages `.portpool.env` in `.gitignore`.

This module does not allocate ports; it only renders known state.

### Process Inspector

`src/process.rs`

Finds host processes listening on assigned ports using `lsof`.

Kept isolated because the implementation is platform-specific.

### Compose Runner

`src/compose.rs`

Wraps `docker compose` with:

- `--project-name`
- `--env-file .portpool.env`

Takes `(&Identity, &[String])` and assumes the env file is already on disk. Callers write the env file before invoking `run_compose`. For v1 this shells out to Docker instead of using the Docker API directly.

### Command Layer

`src/commands/`

Owns user interaction, command parsing, confirmations, and printed output.

One file per subcommand. Each command function loads `App` (or `Identity` for `init`) and delegates to the lower-level modules. Shared helpers (`confirm`, `truncate`) live in `src/commands/mod.rs`.

## Verification

Run `cargo test --locked --all-targets --all-features`. The suite has two layers:

- **Unit tests** — `#[cfg(test)] mod tests` inline in each source module (39 tests across `identity.rs`, `config.rs`, `env.rs`, `lease.rs`).
- **Integration tests** — `tests/lifecycle.rs` (3 tests) exercises the compiled binary via `assert_cmd`, covering the full `init → setup → status → release → clean` lifecycle.

Both layers are hermetic: each test gets its own `tempfile::tempdir()` and an isolated `$HOME`, so tests share no filesystem state. DB-level hermeticity in `lease.rs` tests is enabled by `LeaseDb::open_at(path)`, which accepts an explicit SQLite path instead of deriving it from `state_dir()`.

## Known Quirks (deferred to M3)

These rough edges exist in the current code and are intentionally not fixed until there is test coverage to guard the behavior change.

| Location | Issue | Deferred to |
|---|---|---|
| `app.rs::App::ensure_setup` | Compares lease count against service count, not service names. Renaming a service in `.ports.yml` keeps the stale lease. | M3 |
| `lease.rs::LeaseDb::open` | `open()` calls `init()` internally; `App::setup` calls `db.init()` again. Idempotent but redundant. | M3 (pure cleanup) |
| `process.rs::PortOwner.known` | Field is always `true`; the `Some(_) if !known` branch in `cmd_status` is dead code. | M3 (pure cleanup) |

## Out Of Scope For V1

- background daemon
- automatic proxying
- rewriting arbitrary app config
- direct Docker API management
- remote/team-shared port coordination
- full TUI monitor
