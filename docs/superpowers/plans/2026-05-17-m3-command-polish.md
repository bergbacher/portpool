# M3 — Command polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development.

**Goal:** Ship `portpool forget`, fix three M1-deferred findings, simplify status vocabulary, tighten error messages.

**Architecture:** Seven sequential tasks. Deferred fixes land before the new feature so the existing test suite keeps protecting us. Each task ends with the universal verification block.

**Tech Stack:** Rust 1.95, dialoguer 0.11 (MultiSelect + Confirm).

**Spec:** `docs/superpowers/specs/2026-05-17-m3-command-polish-design.md`

---

## Universal verification block

```
cargo fmt --all
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features
```

All must exit 0.

---

## Task 1: Add `dialoguer` dependency

**Files:** `Cargo.toml`

- [ ] **1.1** Append to `[dependencies]`:

```toml
dialoguer = { version = "0.11", default-features = false }
```

`MultiSelect` and `Confirm` are in the base crate; no feature flags needed. Avoid pulling in dialoguer's optional `editor`/`password`/`history`/`completion`/`fuzzy-select` features.

- [ ] **1.2** Run `cargo build` to fetch the dep.

- [ ] **1.3** Commit: `chore(m3): add dialoguer dependency`

---

## Task 2: Apply the three M1 deferred fixes

**Files:** `src/process.rs`, `src/app.rs`, `src/commands/status.rs` (consumer adjustment), `src/commands/ps.rs` (consumer adjustment)

These are three tightly-related bug fixes. Group into one atomic commit so a reviewer can see the whole "M1 quirks resolved" change in one pass.

### 2A — Remove `PortOwner.known`

- [ ] **2.1** In `src/process.rs`:
  - Delete the `known` field from `struct PortOwner`.
  - Update `port_owner` to construct `PortOwner { pid, command }` (no `known` field).
  - Remove the `known: true` line.
  - `PortOwner::display` unchanged.

- [ ] **2.2** In `src/commands/status.rs`, update the status-label match:

```rust
let status = match &owner {
    Some(_) => "active",
    None => "stale",
};
```

Add a one-line doc comment above:

```rust
// "active" = lease has a host listener; "stale" = lease present but no listener.
// "orphan" (a listener on a dynamic port with NO lease) is not detected in v1.
```

- [ ] **2.3** In `src/commands/ps.rs`: it currently calls `port_owner(...).display()` — that path doesn't read `.known`, so no change needed. Verify by grep: `grep -n "\.known" src/`. Should return zero matches after Task 2A is done.

### 2B — `App::ensure_setup` name-set comparison

- [ ] **2.4** In `src/app.rs`, replace `ensure_setup`'s body:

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

### 2C — Remove redundant `db.init()` from `App::setup`

- [ ] **2.5** In `src/app.rs::setup`, delete the leading `self.db.init()?;` line. `LeaseDb::open_at` already calls `init()` internally.

### Verify and commit

- [ ] **2.6** **VERIFY**. The existing test suite (42 tests) must still pass — none of these fixes break documented behavior.

- [ ] **2.7** Commit: `fix(m3): resolve three M1-deferred findings`. Body should reference each finding by name.

---

## Task 3: Add Commands::Forget variant

**Files:** `src/cli.rs`, `src/main.rs`

- [ ] **3.1** In `src/cli.rs`, add a new variant inside `enum Commands`:

```rust
/// Delete every lease for a chosen worktree.
Forget {
    /// Worktree name (as shown in `portpool status`). Optional;
    /// when omitted, opens an interactive picker.
    worktree: Option<String>,
    /// Skip the confirmation prompt.
    #[arg(short, long)]
    yes: bool,
},
```

- [ ] **3.2** In `src/main.rs`, add a stub arm to keep the build green before Task 4 implements `cmd_forget`:

```rust
Commands::Forget { worktree, yes } => {
    // Implemented in Task 4 by commands::forget::cmd_forget
    commands::forget::cmd_forget(&cwd, worktree.as_deref(), yes)?;
    Ok(ExitCode::SUCCESS)
}
```

This will not compile until Task 4. Continue without verifying; Task 4 closes the loop.

- [ ] **3.3** No commit yet; Task 4 commits the combined CLI + implementation.

---

## Task 4: Implement `cmd_forget`

**Files:** `src/commands/mod.rs`, `src/commands/forget.rs` (new)

- [ ] **4.1** In `src/commands/mod.rs`, add `pub(crate) mod forget;` to the module list (alphabetically: between `env` and `init`).

- [ ] **4.2** Create `src/commands/forget.rs`:

```rust
use crate::app::App;
use crate::lease::{Lease, LeaseDb};
use anyhow::{Context, Result, bail};
use dialoguer::{Confirm, MultiSelect};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn cmd_forget(cwd: &Path, worktree: Option<&str>, yes: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let groups = group_by_worktree(&app.db.all_leases()?);

    if groups.is_empty() {
        println!("No worktrees recorded");
        return Ok(());
    }

    let selected: Vec<&WorktreeGroup> = match worktree {
        Some(name) => {
            let matches: Vec<&WorktreeGroup> =
                groups.iter().filter(|g| g.worktree_name == name).collect();
            match matches.len() {
                0 => bail!("no worktree found with name '{name}'"),
                1 => matches,
                n => bail!(
                    "ambiguous worktree name '{name}' — matches {n} worktrees. \
                     Run 'portpool forget' (no arg) to disambiguate interactively."
                ),
            }
        }
        None => {
            let items: Vec<String> = groups
                .iter()
                .map(|g| format!("{} ({}) — {} lease(s)", g.worktree_name, g.repo_id, g.lease_count))
                .collect();
            let picks = MultiSelect::new()
                .with_prompt("Pick worktrees to forget")
                .items(&items)
                .interact()
                .with_context(|| "no worktree name supplied and stdin is not a terminal; pass <worktree-name> explicitly when piping")?;
            if picks.is_empty() {
                println!("Nothing to forget");
                return Ok(());
            }
            picks.iter().map(|&i| &groups[i]).collect()
        }
    };

    if !yes {
        let ok = Confirm::new()
            .with_prompt(format!(
                "Forget {} worktree(s) and their lease assignments?",
                selected.len()
            ))
            .default(false)
            .interact()
            .with_context(|| "could not read confirmation")?;
        if !ok {
            println!("Aborted");
            return Ok(());
        }
    }

    for group in selected {
        let removed = app.db.release_worktree(&group.worktree_id)?;
        println!(
            "Forgot {removed} lease(s) for {}",
            group.worktree_name
        );
    }
    Ok(())
}

struct WorktreeGroup {
    worktree_id: String,
    worktree_name: String,
    repo_id: String,
    lease_count: usize,
}

fn group_by_worktree(leases: &[Lease]) -> Vec<WorktreeGroup> {
    let mut by_id: BTreeMap<String, WorktreeGroup> = BTreeMap::new();
    for lease in leases {
        by_id
            .entry(lease.worktree_id.clone())
            .and_modify(|g| g.lease_count += 1)
            .or_insert_with(|| WorktreeGroup {
                worktree_id: lease.worktree_id.clone(),
                worktree_name: lease.worktree_name.clone(),
                // Lease doesn't carry repo_id by current schema; fall back to worktree_id
                // prefix. (LeaseDb stores repo_id but doesn't expose it on Lease today.)
                repo_id: lease.worktree_id.clone(),
                lease_count: 1,
            });
    }
    by_id.into_values().collect()
}
```

**Note on `repo_id`:** the current `Lease` struct does not surface `repo_id` (it's in the DB schema and the `INSERT` path but `row_to_lease` does not read it). Rather than expand the public `Lease` API in M3, we display `worktree_id` in the picker as the disambiguating context. If two worktrees share a name (the ambiguous case), the user can still distinguish them by full path in the picker.

- [ ] **4.3** **VERIFY**.

- [ ] **4.4** Commit: `feat(m3): portpool forget — interactive worktree picker`

---

## Task 5: Kill confirmation tweak + error-message pass

**Files:** `src/commands/kill.rs`, `src/identity.rs`, `src/config.rs`, `src/lease.rs`, `src/commands/init.rs`, `src/commands/run.rs`, `src/commands/compose.rs`

Pure text edits, no logic change.

### 5A — Kill confirmation

- [ ] **5.1** In `src/commands/kill.rs`, replace the existing confirmation prompt:

```rust
let prompt = if docker {
    format!(
        "Kill {} process(es) and stop docker compose project {}?",
        owners.len(),
        app.identity.compose_project_name
    )
} else {
    format!("Kill {} process(es)?", owners.len())
};
if !confirm(&format!("{prompt} [y/N] "))? {
    println!("Aborted");
    return Ok(());
}
```

Removes the generic "Continue?" prompt; user sees what they're approving.

### 5B — Error-message rewrites

Apply each rewrite in the exact location named. These are 8 small string edits.

- [ ] **5.2** `src/identity.rs::Identity::detect` — the `.context("not inside a Git worktree")` becomes:

```rust
.context("current directory is not inside a Git worktree (portpool needs git to identify the repo + worktree)")
```

- [ ] **5.3** `src/config.rs::PortConfig::load` — the `format!("missing {}", path.display())` becomes:

```rust
format!("no .ports.yml found at {} — run 'portpool init' to create one", path.display())
```

- [ ] **5.4** Same function, change `format!("failed to parse {}", path.display())` to:

```rust
format!("could not parse {} as YAML", path.display())
```

(The `with_context` retains the underlying serde error inline; "could not parse … as YAML" + the chained reason reads cleanly.)

- [ ] **5.5** Same function, change `bail!("{CONFIG_FILE} must define at least one service")` to:

```rust
bail!(".ports.yml must define at least one service under 'services:'")
```

- [ ] **5.6** `src/lease.rs::allocate_port` — the existing bail:

```rust
bail!("no available {protocol} ports in {FIRST_DYNAMIC_PORT}-{LAST_DYNAMIC_PORT}")
```

becomes:

```rust
bail!(
    "no available {protocol} ports in {FIRST_DYNAMIC_PORT}-{LAST_DYNAMIC_PORT} \
     — run 'portpool status --all' to see existing leases"
)
```

- [ ] **5.7** `src/commands/init.rs` — `bail!("{} already exists", path.display())` becomes:

```rust
bail!(".ports.yml already exists at {}", path.display())
```

- [ ] **5.8** `src/commands/run.rs` — `bail!("missing command after --")` becomes:

```rust
bail!("missing command after '--' (example: portpool run -- pnpm dev)")
```

- [ ] **5.9** `src/commands/compose.rs` — `bail!("missing docker compose command")` becomes:

```rust
bail!("missing docker compose subcommand (example: portpool compose up)")
```

### Verify and commit

- [ ] **5.10** **VERIFY**. The existing tests check for some error fragments — re-running may surface tests that need their expected-fragment strings updated. If so, update the test assertions to match the new messages (do NOT revert the messages).

Likely affected tests (audit + fix as needed):
- `config::tests::*` tests that check error-message fragments
- `tests::lifecycle::init_twice_errors_second_time` (checks for "already exists" — still passes because the new message still contains "already exists")
- `tests::lifecycle::update_check_without_install_metadata_says_not_wired` (untouched)

- [ ] **5.11** Commit: `polish(m3): tighten kill confirmation prompt and rewrite top-level error messages`

---

## Task 6: New tests for M3 behaviors

**Files:** `tests/lifecycle.rs`, `src/app.rs::tests` (new module, since app.rs has no tests yet)

### 6A — Integration tests

- [ ] **6.1** Append to `tests/lifecycle.rs`:

**`setup_after_service_rename_drops_stale_lease`**

```rust
#[test]
fn setup_after_service_rename_creates_lease_for_new_name() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path()).arg("init").assert().success();
    fs::write(repo.join(".ports.yml"), include_str!("fixtures/three-services.yml")).unwrap();
    portpool(&repo, home_tmp.path()).arg("setup").assert().success();

    // Rename `api` to `gateway` in .ports.yml
    let original = fs::read_to_string(repo.join(".ports.yml")).unwrap();
    let renamed = original.replace("  api:", "  gateway:").replace("API_PORT", "GATEWAY_PORT");
    fs::write(repo.join(".ports.yml"), renamed).unwrap();

    portpool(&repo, home_tmp.path()).arg("setup").assert().success();
    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();
    assert!(env_text.contains("GATEWAY_PORT="), "expected GATEWAY_PORT in env:\n{env_text}");
}
```

**`forget_explicit_name_yes_removes_leases`**

```rust
#[test]
fn forget_explicit_name_yes_removes_leases() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path()).arg("init").assert().success();
    fs::write(repo.join(".ports.yml"), include_str!("fixtures/three-services.yml")).unwrap();
    portpool(&repo, home_tmp.path()).arg("setup").assert().success();

    portpool(&repo, home_tmp.path())
        .args(["forget", "portpool-test", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Forgot 3 lease(s) for portpool-test"));

    portpool(&repo, home_tmp.path())
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("No leases found"));
}
```

**`forget_unknown_name_errors`**

```rust
#[test]
fn forget_unknown_name_errors() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .args(["forget", "does-not-exist", "--yes"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("no worktree found with name 'does-not-exist'"));
}
```

**`kill_yes_with_no_targets_exits_clean`**

```rust
#[test]
fn kill_yes_with_no_targets_exits_clean() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .args(["kill", "--yes"])
        .assert()
        .success();
}
```

### 6B — Unit test for the ensure_setup name-set fix

- [ ] **6.2** Append `#[cfg(test)] mod tests` block to `src/app.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServiceConfig;
    use std::collections::BTreeMap;

    fn fixture_app(home: &std::path::Path, services: Vec<&str>) -> App {
        // Build a fake identity pointed at home (so state_dir lands there)
        // and a config with the given service names.
        let identity = Identity {
            repo_root: home.to_path_buf(),
            repo_id: "test-repo".into(),
            repo_name: "test-repo".into(),
            worktree_id: home.display().to_string(),
            worktree_name: "test".into(),
            compose_project_name: "test-repo-test-deadbeef".into(),
        };
        let mut svc_map = BTreeMap::new();
        for s in services {
            svc_map.insert(
                s.to_string(),
                ServiceConfig {
                    target: 3000,
                    env: format!("{}_PORT", s.to_uppercase()),
                    protocol: None,
                },
            );
        }
        let config = PortConfig { services: svc_map };
        let db = crate::lease::LeaseDb::open_at(&home.join("leases.sqlite")).unwrap();
        App { identity, config, db }
    }

    #[test]
    fn ensure_setup_reallocates_when_service_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let app1 = fixture_app(dir.path(), vec!["web", "api"]);
        let _ = app1.setup().unwrap();
        drop(app1);

        // Reopen with a renamed service
        let app2 = fixture_app(dir.path(), vec!["web", "gateway"]);
        let leases = app2.ensure_setup().unwrap();
        let names: std::collections::BTreeSet<&str> =
            leases.iter().map(|l| l.service_name.as_str()).collect();
        assert!(names.contains("gateway"), "expected gateway in {:?}", names);
    }

    #[test]
    fn ensure_setup_skip_when_names_match() {
        let dir = tempfile::tempdir().unwrap();
        let app = fixture_app(dir.path(), vec!["web", "api"]);
        let first = app.setup().unwrap();
        let second = app.ensure_setup().unwrap();
        // Same host_ports across both calls (no reallocation)
        let ports1: Vec<u16> = first.iter().map(|l| l.host_port).collect();
        let ports2: Vec<u16> = second.iter().map(|l| l.host_port).collect();
        assert_eq!(ports1, ports2);
    }
}
```

- [ ] **6.3** **VERIFY**. New test count: 42 + 4 integration + 2 unit = 48.

- [ ] **6.4** Commit: `test(m3): forget command + ensure_setup rename + kill-yes-empty`

---

## Task 7: Docs cleanup + final acceptance

**Files:** `docs/commands.md`, `TODO.md`, `docs/architecture.md`

- [ ] **7.1** In `docs/commands.md`, add a `## portpool forget` section after `## portpool clean`:

```markdown
## `portpool forget [worktree-name]`

Removes all lease records for a specific worktree.

Without an argument, opens an interactive multi-select picker over every worktree in the local lease store.

With a worktree name (the same value `portpool status` prints in the WORKTREE column), removes that worktree's leases non-interactively. If multiple worktrees share the same name (different repos), the command fails and asks you to disambiguate via the interactive picker.

`--yes` skips the confirmation prompt.

Examples:

```bash
portpool forget                          # pick interactively
portpool forget feature-cart --yes       # delete one worktree's leases
```
```

- [ ] **7.2** In `TODO.md`, remove the first entry (`- [ ] need to be able to list and then select repo+worktree entries to delete`). If `TODO.md` now contains only the second entry, leave it as-is for M4.

- [ ] **7.3** In `docs/architecture.md`, find the "Known Quirks" section. All three quirks shipped in this milestone. Either:
  - Delete the entire section, OR
  - Replace it with a one-line note: `*All M1-deferred quirks were resolved in M3 (2026-05-17).*`

Pick whichever fits the surrounding doc style. (If the section is a table, deleting the rows + the table is fine.)

- [ ] **7.4** Final acceptance:

```bash
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features
grep -rn "\.known" src/
grep -n "self.db.init()" src/app.rs
grep -n '"occupied"' src/
```

The last three greps must return empty output (proves the three deferred fixes shipped).

- [ ] **7.5** Commit: `docs(m3): document portpool forget; remove resolved Known Quirks`

---

## Self-Review

**Spec coverage:**

| Spec item | Task |
|---|---|
| `dialoguer` dep | Task 1 |
| `PortOwner.known` removed | Task 2A |
| `App::ensure_setup` name-set | Task 2B |
| Redundant `db.init()` removed | Task 2C |
| Status active/stale collapse | Task 2A (status.rs consumer) |
| `Commands::Forget` variant | Task 3 |
| `cmd_forget` implementation | Task 4 |
| Kill confirmation tightening | Task 5A |
| Error-message rewrites (8 sites) | Task 5B |
| 4 integration tests + 2 unit tests | Task 6 |
| `docs/commands.md` updates | Task 7.1 |
| `TODO.md` entry #1 deleted | Task 7.2 |
| Known Quirks section cleared | Task 7.3 |
| Final acceptance grep | Task 7.4 |

**Placeholder scan:** All code blocks are complete. No "TBD" / "TODO" markers.

**Type consistency:** `Identity`, `Lease`, `LeaseDb`, `PortConfig`, `ServiceConfig`, `PortOwner`, `App` field names match what M1+M2 shipped.

---

Per the extended-superpowers-workflow override, execute via subagent-driven-development.
