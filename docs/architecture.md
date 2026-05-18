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
| `src/update.rs` | Self-update against GitHub Releases | `InstallMetadata`, `check_and_apply` |
| `src/changelog.rs` | Changelog fetcher + parser | HTTP fetch of `CHANGELOG.md` from GitHub raw; Keep-A-Changelog parser; version-range selectors; renderer. `fetch_and_show_since` is the thin orchestrator consumed by `update.rs` and `commands/changelog.rs`. |
| `src/compose.rs` | Compose Runner | `docker compose` wrapper; takes `(&Identity, &[String])`, assumes env file already on disk |
| `src/commands/mod.rs` | Command Layer | Shared helpers (`confirm`, `truncate`) and submodule declarations |
| `src/commands/{init,setup,env,run,compose,status,ps,kill,release,clean,update,changelog}.rs` | Command Layer | One file per subcommand; owns user interaction and printed output |

## Dependency Flow

The module graph is strictly layered and acyclic:

```
main / cli
    └─ commands/*
           ├─ app
           │     ├─ identity
           │     ├─ config
           │     └─ lease ── identity
           ├─ env ── identity, config, lease
           ├─ compose ── identity, env (ENV_FILE constant only)
           ├─ process
           ├─ update ── lease (state_dir only), changelog
           └─ changelog (src/changelog.rs — pure logic + fetch)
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

The lease store is responsible for stable assignments and conflict avoidance. The port allocator scans 30000–59999 from low to high and picks the first free port. `state_dir()` is `pub(crate)` and is also used by `update.rs` and `commands/changelog.rs` to locate `install.json`; if additional callers appear, lift it to a dedicated `src/paths.rs` module.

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

### Changelog

`src/changelog.rs`

Fetches and parses the project's `CHANGELOG.md` from GitHub raw content. Entities:

- `Section` — a single version's entry: `version` (no leading `v`, brackets stripped), `date` (`Option<String>`), `body` (trimmed Markdown).
- `parse_sections` — pure parser; accepts `## [version] — date` headings with em-dash, en-dash, or hyphen as the date separator. `[Unreleased]` is parsed as a `Section` but filtered out by all selectors.
- `select_version` — returns the section matching a specific version; `v`-prefix on the query is normalized. Never returns `[Unreleased]`.
- `select_since` — returns sections strictly newer than a baseline version, preserving CHANGELOG order (newest first). Normalizes `v`-prefix on both sides. Excludes `[Unreleased]`.
- `render` — reconstructs `## [ver] — date` headings above each body; prepends an optional header string; returns empty string for an empty slice.
- `fetch_changelog` — the only function that touches the network; hits `raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md` with the project's `User-Agent` pattern.
- `fetch_and_show_since` — thin orchestrator used by `portpool update`: fetch + parse + `select_since` + `render` with a "What's new since X:" header. Returns `Err` only on HTTP failure so callers choose how to surface it.

`--all` in `portpool changelog` bypasses the parser entirely and prints the raw fetched string, preserving `[Unreleased]` — that is the only path where `[Unreleased]` reaches the user.

`resolve_install_context` in `src/commands/changelog.rs` resolves `(repo, tag)` for the fetch: (1) `~/.local/state/portpool/install.json`; (2) `PORTPOOL_REPO` env var + compiled `CARGO_PKG_VERSION`; (3) `"bergbacher/portpool"` + compiled version. An explicitly empty `PORTPOOL_REPO` short-circuits to a bail with an actionable error message and is used as the integration-test escape hatch.

### Command Layer

`src/commands/`

Owns user interaction, command parsing, confirmations, and printed output.

One file per subcommand. Each command function loads `App` (or `Identity` for `init`) and delegates to the lower-level modules. Shared helpers (`confirm`, `truncate`) live in `src/commands/mod.rs`.

## Verification

Run `cargo test --locked --all-targets --all-features`. The suite has two layers:

- **Unit tests** — `#[cfg(test)] mod tests` inline in each source module (68 tests: 41 across `identity.rs`, `config.rs`, `env.rs`, `lease.rs`, `app.rs`; 27 in `changelog.rs` covering the parser, selectors, compare, and renderer).
- **Integration tests** — `tests/lifecycle.rs` (14 tests) exercises the compiled binary via `assert_cmd`, covering init/setup/status/release/clean lifecycle, `forget` and rename scenarios, the `update --check` GH-API path, and the `portpool changelog` bail path.

Both layers are hermetic: each test gets its own `tempfile::tempdir()` and an isolated `$HOME`, so tests share no filesystem state. DB-level hermeticity in `lease.rs` tests is enabled by `LeaseDb::open_at(path)`, which accepts an explicit SQLite path instead of deriving it from `state_dir()`.

## Known Quirks

*All M1-deferred quirks were resolved in M3 (2026-05-17).*

## Out Of Scope For V1

- background daemon
- automatic proxying
- rewriting arbitrary app config
- direct Docker API management
- remote/team-shared port coordination
- full TUI monitor
