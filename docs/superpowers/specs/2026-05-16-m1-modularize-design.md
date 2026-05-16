---
status: Approved
autonomy: hands-off
milestone: M1
---

# M1 — Modularize `src/main.rs`

## Goal

Split the 953-line `src/main.rs` into focused modules matching [`docs/architecture.md`](../../architecture.md), with **zero behavior change**. Verified by a smoke-test script that produces byte-identical output before and after the split.

This is the foundation for M2 (test foundation) — refactoring on cold code is cheap; refactoring with tests + features layered on top is expensive.

## Scope

**In scope:**

- Move existing code in `src/main.rs` into new modules
- Adjust visibility and imports so the binary still builds
- Add a `scripts/smoke.sh` regression harness and a committed baseline
- Update `src/main.rs` to be a thin `clap` entry point

**Out of scope (do not change in M1):**

- Behavior of any command (smoke baseline enforces this)
- Public CLI surface (no new flags, no renamed commands, no removed flags)
- `Cargo.toml` dependencies (no adds, no removes)
- Tests under `tests/` (M2 territory)
- Any of the "Deferred Findings" listed below
- `docs/architecture.md` content (it already describes the target shape)

## Module Map

The binary crate gets these modules, all wired via `mod` in `src/main.rs`. Each maps to a concept from `docs/architecture.md`.

| File | Responsibility | Items (visibility) |
|---|---|---|
| `src/main.rs` | Entry point + CLI parsing only | `main()`, `run()`, `Cli`, `Commands` (private) |
| `src/app.rs` | Orchestration: composes Identity + PortConfig + LeaseDb | `pub(crate) struct App`; `App::load`, `App::setup`, `App::ensure_setup` |
| `src/identity.rs` | Repo + worktree detection, Compose project-name derivation | `pub(crate) struct Identity`; `Identity::detect`; private: `repo_name`, `sanitize_compose_name`, `stable_hash`, `git` |
| `src/config.rs` | `.ports.yml` load + parse | `pub(crate) const CONFIG_FILE`; `pub(crate) struct PortConfig`, `pub(crate) struct ServiceConfig`; private: `validate_service_name` |
| `src/lease.rs` | SQLite store + allocation | `pub(crate) struct Lease`, `pub(crate) struct LeaseDb` + all DB methods; `pub(crate) fn state_dir`, `pub(crate) fn now`; private: `row_to_lease`, `FIRST_DYNAMIC_PORT`, `LAST_DYNAMIC_PORT`, `port_is_available` |
| `src/env.rs` | `.portpool.env` rendering + gitignore wiring | `pub(crate) const ENV_FILE`; `pub(crate) fn write_env_file`, `pub(crate) fn env_pairs`, `pub(crate) fn ensure_gitignore`, `pub(crate) fn shell_quote` |
| `src/process.rs` | `lsof`-based process inspection + kill | `pub(crate) struct PortOwner`; `pub(crate) fn port_owner`, `pub(crate) fn kill_pid` |
| `src/compose.rs` | `docker compose` wrapper | `pub(crate) fn run_compose(identity: &Identity, args: &[String]) -> Result<i32>` |
| `src/commands/mod.rs` | Shared command helpers | `pub(crate) fn confirm`, `pub(crate) fn truncate` |
| `src/commands/init.rs` | `portpool init` | `pub(crate) fn cmd_init` |
| `src/commands/setup.rs` | `portpool setup` (delegates to `App::setup`, owns its output) | `pub(crate) fn cmd_setup`; private: `print_setup` |
| `src/commands/env.rs` | `portpool env` | `pub(crate) fn cmd_env` |
| `src/commands/run.rs` | `portpool run -- …` | `pub(crate) fn cmd_run`; private: `run_with_env` |
| `src/commands/compose.rs` | `portpool compose <args…>` | `pub(crate) fn cmd_compose` |
| `src/commands/status.rs` | `portpool status [--all]` | `pub(crate) fn cmd_status` |
| `src/commands/ps.rs` | `portpool ps` | `pub(crate) fn cmd_ps`; private: `print_processes` |
| `src/commands/kill.rs` | `portpool kill …` | `pub(crate) fn cmd_kill` |
| `src/commands/release.rs` | `portpool release` | `pub(crate) fn cmd_release` (owns its own "Released N lease(s)…" output line) |
| `src/commands/clean.rs` | `portpool clean [--all]` | `pub(crate) fn cmd_clean` |
| `src/commands/update.rs` | `portpool update [--check]` | `pub(crate) fn cmd_update` |

### Placement rationale (the non-obvious ones)

- **`App` in `app.rs`**: It bundles all three lower-level concepts (identity/config/db) and exposes setup orchestration. Putting it in any single one of those modules would create an inverted dependency. `architecture.md` calls this "orchestration" — naming the file `app.rs` because `orchestration.rs` is awkward; the canonical name in CLI Rust is `App`.
- **`App` does NOT own env rendering anymore**: `App::write_env` and `App::env_pairs` move out. `App::setup` now calls `env::write_env_file(&self.identity, &self.config, &leases)` and `env::env_pairs(&self.config, &self.identity, &leases)`. Keeps env-rendering a pure function of (identity, config, leases).
- **`compose::run_compose` does NOT write the env file**: the current monolith writes env as a side effect inside `run_compose` (line 741). Post-split, `run_compose` takes only `(&Identity, &[String])` and assumes the env file is already on disk. Callers (`cmd_compose`, `cmd_kill`) get fresh leases + write env first via `App::ensure_setup()`, then call `compose::run_compose`. This breaks the inverted dependency that would otherwise force `compose.rs` to import `app.rs` or `env.rs`.
- **`cmd_release` owns its own output**: the current monolith prints "Released N lease(s)…" directly in `main.rs::run()` (line 94). Post-split, that line moves into `cmd_release` so `main.rs::run()` uniformly delegates to a `cmd_<name>(...)` function for every command.
- **`port_is_available` in `lease.rs`**: Its only caller is `LeaseDb::allocate_port`. Conceptually it's process-touching, but co-locating it with the allocator keeps the allocation algorithm readable.
- **`ensure_gitignore` in `env.rs`**: Its job is to make sure `.portpool.env` is ignored — same artifact family.
- **`state_dir` in `lease.rs` (not its own file)**: Two callers (`LeaseDb::open` and `cmd_update`). Not enough for `paths.rs`. Tiny pub(crate) re-export.
- **`run_with_env` private to `commands/run.rs`**: Single caller, kept local.
- **`print_setup` / `print_processes` move into their command files**: They are presentation, owned by the command layer.

### Visibility

- `pub(crate)` for cross-module use
- No `pub` items — this is a binary crate, no library API surface
- Module-private helpers stay private

### Crate type

Binary crate. No `[lib]` section added to `Cargo.toml`.

## Smoke-Test Safety Net

`scripts/smoke.sh` exercises one full lifecycle against an isolated environment and produces deterministic output to diff against a committed baseline.

### Isolation strategy

- Tempdir 1: a fake repo (`git init`, write `.ports.yml`, become `cwd`).
- Tempdir 2: a fake `$HOME`. Set `HOME` and `GIT_CONFIG_GLOBAL=/dev/null` so `dirs_next::home_dir()` lands in tempdir 2 (where `state_dir()` writes the SQLite) and git config stays clean.
- Trap-cleanup both tempdirs on exit.

### Determinism

- Allocator scans `30000–59999` from low to high and picks the first free port. With an empty state dir, the same ports should be free on the same machine across two runs in close succession — **but not necessarily across machines or CI**. So the smoke script post-processes output: any 4-5-digit number is masked to `PORT` before diffing.
- The Compose project name's 8-char hash is derived from the worktree path, which lives in tempdir 1 (random suffix). So the project-name hash differs between runs. Smoke post-processing also masks `[a-f0-9]{8}\b` to `HASH`.

### Lifecycle exercised

1. `portpool init` — succeed (no pre-existing `.ports.yml`); then run it AGAIN to capture the expected "already exists" error.
2. Write a real `.ports.yml` (web + api + postgres) — overwrite the init-generated stub.
3. `portpool setup` — succeeds, writes `.portpool.env`.
4. `portpool env` — prints exports.
5. `portpool status` — prints leases.
6. `portpool ps` — prints (likely no owners, since nothing is bound).
7. `portpool release` — releases leases.
8. `portpool status` — prints empty.
9. `portpool clean` — idempotent on empty state.
10. `portpool update --check` — prints the "no installer metadata" message.

Each step's stdout + stderr + exit code is captured and concatenated into one transcript. The transcript is masked (PORT + HASH) and then diffed against `scripts/smoke.baseline.txt`.

### Workflow

1. Write `scripts/smoke.sh`.
2. Build current monolithic `src/main.rs` (`cargo build --release`).
3. Run smoke against that binary, save masked output as `scripts/smoke.baseline.txt`.
4. **Commit** `scripts/smoke.sh` and `scripts/smoke.baseline.txt`.
5. Perform the module split commits.
6. Re-run smoke. Diff must be empty.

`scripts/smoke.sh` and the baseline stay in the repo for now. M2 will promote them into real `cargo test` integration tests and delete the script.

## Acceptance Criteria

- `cargo build` passes
- `cargo clippy --locked --all-targets --all-features -- -D warnings` passes
- `cargo fmt --all -- --check` passes
- `bash scripts/smoke.sh` exits 0 and produces a transcript byte-identical to `scripts/smoke.baseline.txt`
- `src/main.rs` is < 100 lines
- No new module file exceeds ~250 lines
- No `pub` items in the new modules (only `pub(crate)`)
- CI (`.github/workflows/build.yml`) still green on Linux, macOS, Windows

## Validator Findings (deferred)

These rough edges exist in the current `src/main.rs` and are **not fixed in M1** — they would be behavior changes without test coverage. They are logged here for M2 / M3 pickup.

| Severity | Lens | Location (post-split) | Recommendation | Why deferred |
|---|---|---|---|---|
| P3 | SoC | `app.rs::App::ensure_setup` | Compare lease service names against current config keys, not just count. Renaming a service in `.ports.yml` currently keeps the stale lease. | Behavior change; needs M2 tests to cover before fixing. |
| P3 | SoC | `lease.rs::LeaseDb::open` | Stop double-`init()` (open() already calls init(); App::setup calls db.init() again). Idempotent today but redundant. | Pure cleanup; fits M3. |
| P3 | SoC | `process.rs::PortOwner.known` | Field is always `true`; the `Some(_) if !known` branch in `cmd_status` is dead. Either remove the field or wire it for real (e.g., "known PID" vs. "kernel-reported but no command name"). | Pure cleanup; fits M3. |
