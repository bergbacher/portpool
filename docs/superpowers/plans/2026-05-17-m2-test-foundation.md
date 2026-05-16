# M2 — Test foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development.

**Goal:** Cover M1's modules with unit + integration tests, retire `scripts/smoke.sh`.

**Architecture:** Tests live in `#[cfg(test)] mod tests` blocks inline per source module, plus one `tests/lifecycle.rs` integration test that exercises the built binary. Cargo dev-deps: `tempfile`, `assert_cmd`, `predicates`. One small structural change to `lease.rs` (`open_at(path)` inner constructor) so DB-level tests can run hermetically without touching the user's real `$HOME`.

**Tech Stack:** Rust `#[test]`, tempfile, assert_cmd, predicates.

**Spec:** `docs/superpowers/specs/2026-05-17-m2-test-foundation-design.md`

---

## Universal verification block

After every task, run:

```bash
cargo fmt --all
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features
```

All must exit 0. Abbreviated as **VERIFY** in later tasks.

---

## Task 1: Add dev-dependencies

**Files:**
- Modify: `Cargo.toml`

- [ ] **1.1** Append a `[dev-dependencies]` section to `Cargo.toml`:

```toml
[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
```

- [ ] **1.2** Run `cargo build` to fetch the new crates. (Tests will be added in later tasks; build alone is enough to verify the deps resolve.)

- [ ] **1.3** Commit: `chore(m2): add tempfile, assert_cmd, predicates dev-deps`

---

## Task 2: Refactor `LeaseDb::open()` to `open_at(path)` + `open()` wrapper

**Files:**
- Modify: `src/lease.rs`

- [ ] **2.1** In `src/lease.rs`, add `pub(crate) fn open_at(path: &Path) -> Result<Self>` containing the body that currently lives in `open()`, but using the supplied `path` instead of computing it from `state_dir()`. The `open_at` body must:
  - Ensure `path.parent()` exists (`fs::create_dir_all(parent)`)
  - Open the connection at `path`
  - Call `Self::init` internally (the spec's "double-init" deferred finding stays untouched — that's M3)

- [ ] **2.2** Rewrite `open()` to:

```rust
pub(crate) fn open() -> Result<Self> {
    let path = state_dir()?.join("leases.sqlite");
    Self::open_at(&path)
}
```

- [ ] **2.3** Add `use std::path::Path;` to `src/lease.rs` if not already imported.

- [ ] **2.4** **VERIFY** — `cargo test` will still pass (no tests yet for `lease.rs`); the smoke script (still present at this point) must still match its baseline because behavior is unchanged.

- [ ] **2.5** Commit: `refactor(m2): split LeaseDb::open into open_at(path) + open() wrapper`

---

## Task 3: Unit tests for `src/identity.rs`

**Files:**
- Modify: `src/identity.rs` (append `#[cfg(test)] mod tests` block)

- [ ] **3.1** Append the test module covering each test name from the spec's "src/identity.rs::tests" inventory. The module imports `super::*` plus `std::path::PathBuf` as needed.

Tests to write (full names from spec):
- `stable_hash_is_deterministic`
- `stable_hash_differs_per_input`
- `sanitize_compose_name_lowercases`
- `sanitize_compose_name_collapses_runs`
- `sanitize_compose_name_replaces_invalid`
- `sanitize_compose_name_keeps_underscores`
- `sanitize_compose_name_fallback_for_empty`

Each test is a single small `#[test] fn` with one or two assertions. Use literal inputs and explicit expected outputs.

- [ ] **3.2** **VERIFY** (`cargo test` should run all 7 new tests).

- [ ] **3.3** Commit: `test(m2): unit tests for identity module`

---

## Task 4: Unit tests for `src/config.rs`

**Files:**
- Modify: `src/config.rs` (append `#[cfg(test)] mod tests` block)

- [ ] **4.1** Append the test module. Tests use `tempfile::tempdir()` to create a fake repo root, write `.ports.yml` content via `std::fs::write`, then call `PortConfig::load(&tempdir.path())`.

Tests to write (from spec):
- `loads_valid_config`
- `rejects_empty_services_map`
- `rejects_missing_required_field`
- `rejects_empty_env_name`
- `rejects_zero_target_port`
- `rejects_invalid_service_name`
- `accepts_underscores_and_dashes_in_service_name`
- `default_protocol_is_tcp`
- `custom_protocol_preserved`

For "rejects" tests, use `assert!(result.is_err())` and ideally also check the error message contains an expected fragment.

- [ ] **4.2** **VERIFY** (9 new tests; existing tests still pass).

- [ ] **4.3** Commit: `test(m2): unit tests for config module`

---

## Task 5: Unit tests for `src/env.rs`

**Files:**
- Modify: `src/env.rs` (append `#[cfg(test)] mod tests` block)

- [ ] **5.1** Append the test module. Tests need fixture `Identity`, `PortConfig`, and `Lease` values — construct them directly via field access (all fields are `pub(crate)`, so this works from within the crate's tests).

Helper at the top of the test module:

```rust
fn fixture_identity(worktree_name: &str) -> Identity {
    Identity {
        repo_root: PathBuf::from(format!("/tmp/{worktree_name}")),
        repo_id: "github.com/test/repo".to_string(),
        repo_name: "test-repo".to_string(),
        worktree_id: format!("/tmp/{worktree_name}"),
        worktree_name: worktree_name.to_string(),
        compose_project_name: format!("test-repo-{worktree_name}-deadbeef"),
    }
}

fn fixture_lease(service_name: &str, host_port: u16, target_port: u16) -> Lease {
    Lease {
        worktree_id: "/tmp/test".to_string(),
        worktree_name: "test".to_string(),
        service_name: service_name.to_string(),
        protocol: "tcp".to_string(),
        target_port,
        host_port,
    }
}

fn fixture_config(pairs: &[(&str, u16, &str)]) -> PortConfig {
    let mut services = std::collections::BTreeMap::new();
    for (name, target, env) in pairs {
        services.insert(
            name.to_string(),
            ServiceConfig { target: *target, env: env.to_string(), protocol: None },
        );
    }
    PortConfig { services }
}
```

Tests to write (from spec):
- `env_pairs_includes_compose_project_name`
- `env_pairs_skips_lease_without_matching_service`
- `env_pairs_emits_correct_env_var_name`
- `write_env_file_writes_header_and_pairs` (use `tempfile::tempdir()` for the file's destination)
- `write_env_file_overwrites_existing`
- `shell_quote_passes_safe_chars`
- `shell_quote_wraps_unsafe_chars`
- `shell_quote_escapes_single_quote`
- `ensure_gitignore_adds_entry`
- `ensure_gitignore_idempotent`
- `ensure_gitignore_creates_file`

- [ ] **5.2** **VERIFY** (11 new tests).

- [ ] **5.3** Commit: `test(m2): unit tests for env module`

---

## Task 6: Unit tests for `src/lease.rs`

**Files:**
- Modify: `src/lease.rs` (append `#[cfg(test)] mod tests` block)

- [ ] **6.1** Append the test module. Uses `LeaseDb::open_at(tempdir.path().join("leases.sqlite"))` so each test has its own DB.

Reuse `fixture_identity` helper (define locally in this module — do NOT cross-import from `env.rs` tests).

Tests to write (from spec):
- `open_at_creates_schema`
- `open_at_idempotent`
- `get_or_claim_returns_same_lease_on_repeat_call`
- `get_or_claim_assigns_distinct_ports_to_distinct_services`
- `get_or_claim_assigns_distinct_ports_to_distinct_worktrees`
- `allocate_port_respects_dynamic_range`
- `allocate_port_skips_claimed_ports`
- `release_worktree_deletes_only_matching_rows`
- `delete_lease_targets_exact_row`
- `all_leases_returns_every_row_sorted`
- `leases_for_worktree_returns_only_matching_rows`
- `update_target_port_on_repeat_claim`

For `allocate_port_skips_claimed_ports`: claim two leases for two services in the same worktree, observe that the second port ≠ the first. (We cannot easily probe the allocator's internal range scan without exposing `allocate_port`; the observable property is "no two leases share a host_port".)

For `allocate_port_respects_dynamic_range`: assert `30_000 <= lease.host_port <= 59_999`.

- [ ] **6.2** **VERIFY** (12 new tests).

- [ ] **6.3** Commit: `test(m2): unit tests for lease module`

---

## Task 7: Integration tests in `tests/lifecycle.rs`

**Files:**
- Create: `tests/lifecycle.rs`

- [ ] **7.1** Create `tests/lifecycle.rs`. Each test follows this template:

```rust
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::tempdir;

fn portpool(repo: &std::path::Path, home: &std::path::Path) -> Command {
    let mut cmd = Command::cargo_bin("portpool").expect("binary should build");
    cmd.current_dir(repo)
        .env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null");
    cmd
}

fn init_repo(repo: &std::path::Path) {
    Command::new("git").arg("init").arg("-q").current_dir(repo).status().unwrap();
    Command::new("git").args(["config", "user.email", "t@example.invalid"]).current_dir(repo).status().unwrap();
    Command::new("git").args(["config", "user.name", "Test"]).current_dir(repo).status().unwrap();
    Command::new("git").args(["remote", "add", "origin", "https://example.invalid/test.git"]).current_dir(repo).status().unwrap();
}
```

Three tests:

**`lifecycle_init_setup_release_clean`**

```rust
#[test]
fn lifecycle_init_setup_release_clean() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path()).arg("init").assert().success();
    assert!(repo.join(".ports.yml").exists());

    fs::write(repo.join(".ports.yml"), include_str!("fixtures/three-services.yml")).unwrap();

    portpool(&repo, home_tmp.path()).arg("setup").assert().success();
    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();
    assert!(env_text.contains("PORT="));
    assert!(env_text.contains("API_PORT="));
    assert!(env_text.contains("POSTGRES_PORT="));
    assert!(env_text.contains("COMPOSE_PROJECT_NAME="));

    portpool(&repo, home_tmp.path())
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("web").and(predicate::str::contains("api")).and(predicate::str::contains("postgres")));

    portpool(&repo, home_tmp.path())
        .arg("release")
        .assert()
        .success()
        .stdout(predicate::str::contains("Released 3 lease(s)"));

    portpool(&repo, home_tmp.path()).arg("clean").assert().success();
}
```

**`init_twice_errors_second_time`**

```rust
#[test]
fn init_twice_errors_second_time() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path()).arg("init").assert().success();
    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .failure()
        .stderr(predicate::str::contains("already exists"));
}
```

**`update_check_without_install_metadata_says_not_wired`**

```rust
#[test]
fn update_check_without_install_metadata_says_not_wired() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .args(["update", "--check"])
        .assert()
        .success()
        .stdout(predicate::str::contains("No Portpool installer metadata"));
}
```

- [ ] **7.2** Create `tests/fixtures/three-services.yml`:

```yaml
services:
  web:
    target: 3000
    env: PORT

  api:
    target: 8080
    env: API_PORT

  postgres:
    target: 5432
    env: POSTGRES_PORT
```

- [ ] **7.3** **VERIFY** (3 new integration tests).

- [ ] **7.4** Commit: `test(m2): tests/lifecycle.rs integration suite`

---

## Task 8: Retire `scripts/smoke.sh`

**Files:**
- Delete: `scripts/smoke.sh`
- Delete: `scripts/smoke.baseline.txt`
- Remove the `scripts/` directory if empty

- [ ] **8.1** `git rm scripts/smoke.sh scripts/smoke.baseline.txt`. If `scripts/` is then empty, the directory will disappear from git automatically.

- [ ] **8.2** **VERIFY** (all cargo test still pass; we no longer need smoke.sh).

- [ ] **8.3** Commit: `chore(m2): retire smoke.sh — superseded by tests/lifecycle.rs`

---

## Task 9: Final acceptance

- [ ] **9.1** Count tests:

```bash
cargo test --locked --all-targets --all-features 2>&1 | grep -E "test result:" | head
```

Expected: at least 40 tests total across the unit + integration suites; all pass.

- [ ] **9.2** Confirm no `#[ignore]` annotations were introduced:

```bash
grep -rn "#\[ignore" src/ tests/
```

Expected: empty output.

- [ ] **9.3** Confirm smoke script is gone:

```bash
test ! -e scripts/smoke.sh && test ! -e scripts/smoke.baseline.txt && echo "smoke retired"
```

Expected: prints "smoke retired".

- [ ] **9.4** Final acceptance run:

```bash
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features
```

All must exit 0. No commit needed for this task unless there's leftover cleanup.

---

## Self-Review

**Spec coverage:**

| Spec item | Task |
|---|---|
| `tempfile`, `assert_cmd`, `predicates` dev-deps | Task 1 |
| `LeaseDb::open_at(path)` constructor | Task 2 |
| Identity tests (7 named) | Task 3 |
| Config tests (9 named) | Task 4 |
| Env tests (11 named) | Task 5 |
| Lease tests (12 named) | Task 6 |
| `tests/lifecycle.rs` (3 tests) | Task 7 |
| Retire smoke.sh | Task 8 |
| Acceptance check + test count | Task 9 |

**Placeholder scan:** Tests are named with specific assertions; fixtures are concrete.

**Type consistency:** `Identity`, `Lease`, `LeaseDb`, `PortConfig`, `ServiceConfig` field names match what M1 shipped.

---

Per the extended-superpowers-workflow override, execute via subagent-driven-development.
