---
status: Approved
autonomy: hands-off
milestone: M3
---

# M3 — Command polish

## Goal

Close the interactive list-and-delete TODO with a new `portpool forget` command, simplify the status-output vocabulary, fix the three M1-deferred findings, and clean up rough edges in error messages and the kill confirmation flow.

## Scope

**In scope:**

- New `portpool forget` command (interactive picker when run without args)
- Status output: collapse confusing `active`/`occupied`/`free` triad into `active`/`stale`
- Kill confirmation: tighten prompt wording, audit `--yes` paths
- Error-message pass: every `bail!` / `anyhow!` reads cleanly as a user-facing message
- **Fix the three M1 deferred findings:**
  - `App::ensure_setup` — compare lease service names against current config keys, not just count
  - `LeaseDb::open_at` already calls `db.init()`; remove the redundant `self.db.init()?` from `App::setup`
  - `PortOwner.known` field — always-true field; remove it and simplify the status-display logic
- Add `dialoguer = "0.11"` to `[dependencies]` (interactive picker UX)
- Delete entry #1 from `TODO.md` once `portpool forget` ships
- Update CLI surface in `docs/commands.md` to document `portpool forget`
- Add tests for the new command + the three fix behaviors

**Out of scope:**

- The "orphan" status label (would require a separate port-range scan to find processes on dynamic ports NOT in any lease) — deferred to v2 or a later milestone. M3 ships `active`/`stale` only.
- The `Protocol` enum refactor (still deferred)
- Anything beyond the four roadmap deliverables for M3
- The installer / self-update (that's M4)

## Module Map

| File | Change |
|---|---|
| `Cargo.toml` | Add `dialoguer = { version = "0.11", default-features = false }` to `[dependencies]` — we use `MultiSelect` and `Confirm`, both in the base crate (no feature flag needed). |
| `src/cli.rs` | Add `Forget` variant to `Commands` enum: `Forget { worktree: Option<String>, yes: bool }` — the positional arg is a worktree NAME (not a full path), matched against `worktree_name` in the lease DB. |
| `src/commands/mod.rs` | Register `pub(crate) mod forget;` |
| `src/commands/forget.rs` | New file: `pub(crate) fn cmd_forget(cwd: &Path, worktree: Option<&str>, yes: bool) -> Result<()>` |
| `src/commands/status.rs` | Update `cmd_status` to use the new two-label vocabulary (`active` / `stale`) — remove the `"occupied"` arm |
| `src/commands/kill.rs` | Tighten the confirmation prompt; verify `--yes` short-circuits correctly when no targets exist |
| `src/process.rs` | Remove `PortOwner.known` field; `port_owner` stops setting it; consumers simplify accordingly |
| `src/app.rs` | (1) Fix `ensure_setup` to compare service-name sets (not just count) — if the persisted set differs, call `self.setup()`. (2) Remove the redundant `self.db.init()?` from the start of `setup()` |
| `src/main.rs` | Route the new `Commands::Forget` arm to `commands::forget::cmd_forget(...)` |
| `tests/lifecycle.rs` | Add tests: `forget_lists_then_removes`, `forget_with_explicit_id_skips_picker`, `setup_after_service_rename_drops_stale_lease`, `status_label_is_stale_when_no_listener` |
| `src/app.rs` (test block) | Add unit test for the ensure_setup name-set comparison |
| `src/lease.rs` (test block) | No new tests; existing tests already cover idempotency |
| `docs/commands.md` | Document `portpool forget [worktree-id] [--yes]` |
| `docs/architecture.md` | Update "Known Quirks" section: all three quirks shipped — remove the section, OR move it to a "Resolved in M3" note |
| `TODO.md` | Delete entry #1 (interactive list-and-delete) |

## `portpool forget` design

### Surface

```bash
portpool forget                      # interactive multi-select picker
portpool forget <worktree-name>      # non-interactive; matches by worktree_name (the column shown in portpool status)
portpool forget --yes                # interactive picker, skip confirmation
portpool forget <name> --yes         # delete <name>'s leases without confirmation
```

### Behavior

1. List all worktrees from `LeaseDb::all_leases()`, grouped by `(repo_id, worktree_id)`. Each row shows `worktree_name (repo_name) — N lease(s)`.
2. If `<worktree-name>` was supplied on the CLI: filter the lease set by `worktree_name == arg`. If exactly one worktree matches → use it (skip picker). If multiple match (same name in different repos) → `bail!("ambiguous worktree name '{name}' — matches {n} worktrees. Run 'portpool forget' (no arg) to disambiguate interactively.")`. If zero match → `bail!("no worktree found with name '{name}'")`.
3. If no arg: open `dialoguer::MultiSelect` (multi-select). User picks ≥1 worktree(s). Empty selection → print `"Nothing to forget"` and exit 0.
4. If `!yes` and selection non-empty: prompt with `dialoguer::Confirm`: `"Forget N worktree(s) and their lease assignments?"` default no. If declined → print `"Aborted"` and exit 0.
5. Call `LeaseDb::release_worktree(&worktree_id)` for each selected. Print `"Forgot N lease(s) for <worktree_name>"` per worktree.

### Edge cases

- DB empty: print `"No worktrees recorded"` and exit 0
- CLI-supplied name with no match: `bail!("no worktree found with name '{name}'")`
- CLI-supplied name with ambiguous matches: `bail!("ambiguous worktree name … run 'portpool forget' to disambiguate")`
- Non-interactive context (e.g. piped stdin) with no `<worktree-name>`: `dialoguer::MultiSelect::interact()` fails; we wrap that as `bail!("no worktree name supplied and stdin is not a terminal; pass <worktree-name> explicitly when piping")`

### Distinction from `portpool clean`

- `clean` removes leases whose port has no host listener (auto-prune of stale state)
- `forget` removes ALL leases for a chosen worktree, regardless of listener state (intentional manual delete)

## Fix: `App::ensure_setup` name-set comparison

### Current behavior (M1)

```rust
pub(crate) fn ensure_setup(&self) -> Result<Vec<Lease>> {
    let leases = self.db.leases_for_worktree(&self.identity.worktree_id)?;
    if leases.len() == self.config.services.len() {
        env::write_env_file(&self.identity, &self.config, &leases)?;
        return Ok(leases);
    }
    self.setup()
}
```

Bug: if a service is renamed in `.ports.yml`, the count stays the same, the stale lease persists, the new service never gets a port.

### New behavior

```rust
pub(crate) fn ensure_setup(&self) -> Result<Vec<Lease>> {
    let leases = self.db.leases_for_worktree(&self.identity.worktree_id)?;
    let lease_names: std::collections::BTreeSet<&str> =
        leases.iter().map(|l| l.service_name.as_str()).collect();
    let config_names: std::collections::BTreeSet<&str> =
        self.config.services.keys().map(|s| s.as_str()).collect();
    if lease_names == config_names {
        env::write_env_file(&self.identity, &self.config, &leases)?;
        return Ok(leases);
    }
    self.setup()
}
```

`self.setup()` will allocate ports for any new service name and overwrite stale entries via the existing `get_or_claim` upsert (matches on `(worktree_id, service_name, protocol)`). Stale leases for removed services persist in the DB until the user runs `portpool forget` or until a future `clean` pass — that's acceptable; we don't auto-delete on rename.

### Test

`setup_after_service_rename_drops_stale_lease` in `tests/lifecycle.rs`:

1. `portpool init` + write a config with `web` and `api`
2. `portpool setup` — assert two leases assigned
3. Rewrite `.ports.yml` so `api` is now named `gateway` (same `target`, same `env`)
4. `portpool setup` again — assert the call succeeds, `.portpool.env` now has `<gateway's env>` (we use the env name from config; if env was `API_PORT` for both, the env file just stays correct)
5. Don't bother asserting the stale `api` lease is gone; deletion isn't M3 scope. Just assert the new `gateway` lease was created.

## Fix: redundant `db.init()`

Drop the leading `self.db.init()?` line from `App::setup`. `LeaseDb::open_at` already calls it. Schema-create is `IF NOT EXISTS`, so removing the duplicate call is safe.

No new test needed (existing `open_at_idempotent` and the integration lifecycle already cover the path).

## Fix: `PortOwner.known`

- Drop the `known` field from `PortOwner`
- `port_owner` returns `Some(PortOwner { pid, command })` when a listener is found, `None` otherwise
- `commands/status.rs`: status label collapses to `"active"` when `Some(_)`, `"stale"` when `None`. The previous `"occupied"` arm is deleted — it was dead code anyway.

## Kill confirmation

Current prompt: `"Continue? [y/N] "`. New: `"Kill N process(es) and stop docker compose project? [y/N] "` — concrete count + named action, so the user knows what they're approving.

Behavior unchanged for `--yes`. Add an integration test: `kill_yes_with_no_targets_exits_clean`.

## Error-message pass

A grep of all `bail!` / `anyhow!` / `context!` strings reveals ~15 messages. Most are already user-friendly. The ones to revise (concrete list — exhaustive for this milestone):

| Location | Current | Revised |
|---|---|---|
| `src/identity.rs::Identity::detect` | `"not inside a Git worktree"` | `"current directory is not inside a Git worktree (portpool needs git to identify the repo + worktree)"` |
| `src/config.rs::PortConfig::load` | `"missing {path}"` | `"no .ports.yml found at {path} — run 'portpool init' to create one"` |
| `src/config.rs::PortConfig::load` | `"failed to parse {path}"` | `"could not parse {path} as YAML: {reason}"` (let the context handle the reason inline) |
| `src/config.rs::PortConfig::load` | `"{CONFIG_FILE} must define at least one service"` | `".ports.yml must define at least one service under 'services:'"` |
| `src/lease.rs::allocate_port` | `"no available {protocol} ports in {FIRST}-{LAST}"` | `"no available {protocol} ports in {FIRST}-{LAST} — run 'portpool status --all' to see existing leases"` |
| `src/commands/init.rs::cmd_init` | `"{path} already exists"` | `".ports.yml already exists at {path}"` |
| `src/commands/run.rs::cmd_run` | `"missing command after --"` | `"missing command after '--' (example: portpool run -- pnpm dev)"` |
| `src/commands/compose.rs::cmd_compose` | `"missing docker compose command"` | `"missing docker compose subcommand (example: portpool compose up)"` |
| `src/commands/forget.rs` (new) | n/a | `"no worktree found with name '{name}'"`, `"ambiguous worktree name '{name}' — matches {n} worktrees. Run 'portpool forget' (no arg) to disambiguate interactively."`, `"no worktree name supplied and stdin is not a terminal; pass <worktree-name> explicitly when piping"` |

Existing messages NOT touched (already clear): `"failed to write {path}"`, `"failed to run git {args}"`, `"failed to read current directory"`, etc.

## Acceptance Criteria

- `cargo test --locked --all-targets --all-features` passes; ≥ 46 tests total (M2 had 42; M3 adds at least 4 new: forget×2 + rename + kill-yes-empty)
- `cargo clippy --locked --all-targets --all-features -- -D warnings` passes
- `cargo fmt --all -- --check` passes
- `portpool forget` interactively lists worktrees and removes selected ones
- `portpool forget <name> --yes` removes leases non-interactively (matching by `worktree_name`)
- Ambiguous `<name>` (same worktree-name in two repos) produces a clear error pointing to interactive mode
- `portpool status` no longer prints `"occupied"` — only `"active"` or `"stale"`
- The three M1 deferred findings are all fixed (verified by grep: `grep -n "known: true" src/process.rs` returns no match; `grep -n "self.db.init()" src/app.rs` returns no match; `App::ensure_setup` uses `BTreeSet` comparison)
- `TODO.md` no longer contains entry #1 (interactive list-and-delete)
- `docs/commands.md` documents `portpool forget`
- `docs/architecture.md` "Known Quirks" section is empty (or removed) — all three quirks are fixed

## Validator Findings (deferred)

| Severity | Lens | Location | Recommendation | Why deferred |
|---|---|---|---|---|
| P2-structural | SoC | `lease.rs` schema | Protocol enum across `lease.rs`, `process.rs`, `commands/*`. | Still out of scope; widens the milestone. Park for v2. |
| P3 | UX | `commands/status.rs` | Orphan-process detection: scan `30000–59999` for listeners and flag ones not in the lease DB. | Requires a port-range scan distinct from the lease-driven `port_owner` calls. Out of M3 scope; future enhancement. |
