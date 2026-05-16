# M1 — Modularize `src/main.rs` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split the 953-line `src/main.rs` into focused modules matching `docs/architecture.md`, with byte-identical smoke-test output before and after.

**Architecture:** Sequential extraction by dependency order. Independent modules first (`identity`, `config`, `process`), then dependents (`lease`, `env`, `compose`, `app`), then `commands/` tree, finally trim `main.rs`. Each task: extract → `cargo build` → `cargo clippy -D warnings` → `cargo fmt --check` → `bash scripts/smoke.sh` (must match committed baseline) → commit.

**Tech Stack:** Rust 1.95, clap, rusqlite, serde, anyhow.

**Spec:** `docs/superpowers/specs/2026-05-16-m1-modularize-design.md`

---

## Universal verification block

Every task after Task 1 ends with this verification block. The plan abbreviates it as **VERIFY** in later tasks.

```bash
cargo fmt --all
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
bash scripts/smoke.sh
```

Expected: all commands exit 0. `smoke.sh` exits 0 means the masked transcript matches `scripts/smoke.baseline.txt` byte-for-byte. If any step fails, **stop and report**; do not patch around it.

---

## Task 1: Smoke-test harness and baseline

**Files:**
- Create: `scripts/smoke.sh`
- Create: `scripts/smoke.baseline.txt`

- [ ] **Step 1.1: Write `scripts/smoke.sh`**

```bash
#!/usr/bin/env bash
# Portpool M1 regression harness. Runs a full lifecycle in two
# isolated tempdirs (one for the fake repo, one for HOME so
# state_dir() lands there), masks dynamic values (host ports
# and the 8-char project-name hash), and diffs the transcript
# against scripts/smoke.baseline.txt.
#
# Exits 0 if transcript matches baseline.
# Exits 1 if anything diverges (including a previously-unseen
# command failure).

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${PORTPOOL_BIN:-$REPO_ROOT/target/release/portpool}"

if [[ ! -x "$BIN" ]]; then
    echo "smoke: binary not found at $BIN — run 'cargo build --release' first" >&2
    exit 1
fi

# `pwd -P` resolves symlinks so $WORKTREE_DIR matches what portpool's
# canonicalize() will produce — otherwise on macOS the canonical form
# becomes "/private/var/folders/..." and the mask leaves a "/private"
# prefix in the transcript.
REPO_TMP="$(cd "$(mktemp -d)" && pwd -P)"
HOME_TMP="$(cd "$(mktemp -d)" && pwd -P)"
# Fixed-name subdirectory so worktree_name (basename of repo_root) is
# deterministic across runs. mktemp -d produces random basenames that
# would otherwise leak into the worktree-name column and the compose
# project name slug.
WORKTREE_DIR="$REPO_TMP/portpool-smoke"
mkdir "$WORKTREE_DIR"
trap 'rm -rf "$REPO_TMP" "$HOME_TMP"' EXIT

# Isolated git config so user-level config does not leak in.
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_CONFIG_SYSTEM=/dev/null
export HOME="$HOME_TMP"

cd "$WORKTREE_DIR"
git init -q
git config user.email smoke@example.invalid
git config user.name "Smoke Test"
git remote add origin https://example.invalid/smoke/smoke-repo.git

TRANSCRIPT="$(mktemp)"
trap 'rm -rf "$REPO_TMP" "$HOME_TMP" "$TRANSCRIPT"' EXIT

run_step() {
    local label="$1"; shift
    {
        echo "===== $label ====="
        "$@" 2>&1
        echo "exit: $?"
        echo
    } >>"$TRANSCRIPT"
}

run_step "init (fresh)" "$BIN" init
run_step "init (already exists)" "$BIN" init

cat >.ports.yml <<'YAML'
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
YAML

run_step "setup" "$BIN" setup
run_step "env"   "$BIN" env
run_step "status" "$BIN" status
run_step "ps"    "$BIN" ps
run_step "release" "$BIN" release
run_step "status (empty)" "$BIN" status
run_step "clean (empty)"  "$BIN" clean
run_step "update --check" "$BIN" update --check

# Mask dynamic values. Order matters:
#   1. tempdir paths first — they would otherwise get partially
#      eaten by the numeric/hex masks below.
#   2. hex masks before the decimal-port mask, most specific first —
#      an 8-char hex hash can contain 4-5 consecutive decimal digits
#      (≈30% of the time for an 8-hex slice), and if the decimal mask
#      runs first, it eats part of the hash and HASH8 no longer
#      matches.
#
#   - $WORKTREE_DIR -> WORKTREE_DIR
#   - $REPO_TMP     -> REPO_TMP
#   - $HOME_TMP     -> HOME_TMP
#   - 16-hex lowercase chunks (stable_hash output) -> HASH16
#   - 8-hex lowercase boundary (compose project-name hash slice) -> HASH8
#   - 4-5 digit numbers (host ports) -> PORT
MASKED="$(mktemp)"
sed -E \
    -e "s|$WORKTREE_DIR|WORKTREE_DIR|g" \
    -e "s|$REPO_TMP|REPO_TMP|g" \
    -e "s|$HOME_TMP|HOME_TMP|g" \
    -e 's/[0-9a-f]{16}/HASH16/g' \
    -e 's/-[0-9a-f]{8}([^0-9a-f]|$)/-HASH8\1/g' \
    -e 's/[0-9]{4,5}/PORT/g' \
    "$TRANSCRIPT" >"$MASKED"

BASELINE="$REPO_ROOT/scripts/smoke.baseline.txt"
if [[ ! -f "$BASELINE" ]]; then
    cp "$MASKED" "$BASELINE"
    echo "smoke: wrote new baseline at $BASELINE"
    exit 0
fi

if diff -u "$BASELINE" "$MASKED"; then
    echo "smoke: transcript matches baseline"
    exit 0
else
    echo "smoke: transcript diverges from baseline" >&2
    exit 1
fi
```

- [ ] **Step 1.2: Make it executable**

```bash
chmod +x scripts/smoke.sh
```

- [ ] **Step 1.3: Build current monolithic binary and capture baseline**

```bash
cargo build --release
bash scripts/smoke.sh
```

Expected on first run: writes a new `scripts/smoke.baseline.txt` and exits 0.

- [ ] **Step 1.4: Verify baseline is non-empty and readable**

```bash
test -s scripts/smoke.baseline.txt && wc -l scripts/smoke.baseline.txt
```

Expected: line count > 30.

- [ ] **Step 1.5: Re-run smoke to verify baseline self-consistency**

```bash
bash scripts/smoke.sh
```

Expected: "smoke: transcript matches baseline" and exit 0.

- [ ] **Step 1.6: Commit**

```bash
git add scripts/smoke.sh scripts/smoke.baseline.txt
git commit -m "test(m1): smoke-test harness and baseline transcript"
```

---

## Task 2: Extract `src/identity.rs`

**Files:**
- Create: `src/identity.rs`
- Modify: `src/main.rs` (remove the extracted items, add `mod identity; use crate::identity::Identity;`)

**Items to move:** `struct Identity`, `impl Identity`, `fn repo_name`, `fn sanitize_compose_name`, `fn stable_hash`, `fn git`.

- [ ] **Step 2.1: Create `src/identity.rs`**

Move the items listed above verbatim from `src/main.rs`. Add `pub(crate)` to `struct Identity`, all five `Identity` fields, `Identity::detect`. Keep `repo_name`, `sanitize_compose_name`, `stable_hash`, `git` private (no visibility modifier).

File header:

```rust
use anyhow::{Context, Result, bail};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
```

`pub(crate)` items: `struct Identity` (and all six fields: `repo_root`, `repo_id`, `repo_name`, `worktree_id`, `worktree_name`, `compose_project_name`), `fn Identity::detect`.

Private items: `fn repo_name`, `fn sanitize_compose_name`, `fn stable_hash`, `fn git`.

- [ ] **Step 2.2: Update `src/main.rs`**

Near the top of `src/main.rs` (after the existing `use` block), add:

```rust
mod identity;

use crate::identity::Identity;
```

Delete the lines in `src/main.rs` that now live in `identity.rs` (the struct, impl, and the four helper functions). Drop any `use` lines that are now unused (the hashing imports for `DefaultHasher`/`Hash`/`Hasher`).

- [ ] **Step 2.3: VERIFY**

(Run the universal verification block. `smoke.sh` must still match the committed baseline.)

- [ ] **Step 2.4: Commit**

```bash
git add src/identity.rs src/main.rs
git commit -m "refactor(m1): extract identity module"
```

---

## Task 3: Extract `src/config.rs`

**Files:**
- Create: `src/config.rs`
- Modify: `src/main.rs`

**Items to move:** `const CONFIG_FILE`, `struct PortConfig`, `impl PortConfig`, `struct ServiceConfig`, `impl ServiceConfig`, `fn validate_service_name`.

- [ ] **Step 3.1: Create `src/config.rs`**

File header:

```rust
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
```

`pub(crate)` items: `const CONFIG_FILE`, `struct PortConfig` (and its `services` field), `fn PortConfig::load`, `struct ServiceConfig` (and its `target`, `env`, `protocol` fields), `fn ServiceConfig::protocol`.

Private: `fn validate_service_name`.

- [ ] **Step 3.2: Update `src/main.rs`**

Add near the existing `mod identity;`:

```rust
mod config;

use crate::config::{CONFIG_FILE, PortConfig};
```

`ServiceConfig` is reached through `config.services` in setup orchestration — add it to the `use` only if `main.rs` still references it after Task 3 (it will; `print_setup` reads `service.env`). Add it.

```rust
use crate::config::{CONFIG_FILE, PortConfig, ServiceConfig};
```

Delete the moved items and the `BTreeMap` import if it's now unused.

- [ ] **Step 3.3: VERIFY**

- [ ] **Step 3.4: Commit**

```bash
git add src/config.rs src/main.rs
git commit -m "refactor(m1): extract config module"
```

---

## Task 4: Extract `src/process.rs`

**Files:**
- Create: `src/process.rs`
- Modify: `src/main.rs`

**Items to move:** `struct PortOwner`, `impl PortOwner`, `fn port_owner`, `fn kill_pid`.

- [ ] **Step 4.1: Create `src/process.rs`**

File header:

```rust
use anyhow::{Result, bail};
use std::process::Command;
```

`pub(crate)` items: `struct PortOwner` (and its `pid`, `command`, `known` fields), `fn PortOwner::display`, `fn port_owner`, `fn kill_pid`.

- [ ] **Step 4.2: Update `src/main.rs`**

Add:

```rust
mod process;

use crate::process::{PortOwner, kill_pid, port_owner};
```

Delete the moved items from `main.rs`.

- [ ] **Step 4.3: VERIFY**

- [ ] **Step 4.4: Commit**

```bash
git add src/process.rs src/main.rs
git commit -m "refactor(m1): extract process inspection module"
```

---

## Task 5: Extract `src/lease.rs`

**Files:**
- Create: `src/lease.rs`
- Modify: `src/main.rs`

**Items to move:** `const FIRST_DYNAMIC_PORT`, `const LAST_DYNAMIC_PORT`, `struct Lease`, `struct LeaseDb`, `impl LeaseDb`, `fn row_to_lease`, `fn port_is_available`, `fn state_dir`, `fn now`.

`Lease` and `LeaseDb` reference `Identity` (already in `identity.rs`).

- [ ] **Step 5.1: Create `src/lease.rs`**

File header:

```rust
use crate::identity::Identity;
use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use std::fs;
use std::net::{TcpListener, UdpSocket};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
```

`pub(crate)` items: `struct Lease` (and all six fields), `struct LeaseDb`, all `LeaseDb` methods (`open`, `init`, `get_or_claim`, `find`, `leases_for_worktree`, `all_leases`, `release_worktree`, `delete_lease`, `allocate_port`, `is_claimed`), `fn state_dir`, `fn now`.

Private: `const FIRST_DYNAMIC_PORT`, `const LAST_DYNAMIC_PORT`, `fn row_to_lease`, `fn port_is_available`.

- [ ] **Step 5.2: Update `src/main.rs`**

Add:

```rust
mod lease;

use crate::lease::{Lease, LeaseDb, now, state_dir};
```

Delete the moved items. Also drop `TcpListener`, `UdpSocket`, `SystemTime`, `UNIX_EPOCH`, `Connection`, `OptionalExtension`, `params` imports if no other reference remains in `main.rs`.

- [ ] **Step 5.3: VERIFY**

- [ ] **Step 5.4: Commit**

```bash
git add src/lease.rs src/main.rs
git commit -m "refactor(m1): extract lease store module"
```

---

## Task 6: Extract `src/env.rs`

**Files:**
- Create: `src/env.rs`
- Modify: `src/main.rs`

**Items to move:** `const ENV_FILE`, `fn shell_quote`, `fn ensure_gitignore`. **Also move** the methods currently on `App`: `App::write_env` and `App::env_pairs` — these become free `pub(crate) fn write_env_file(...)` and `pub(crate) fn env_pairs(...)` in `env.rs`.

`App::write_env` becomes:

```rust
pub(crate) fn write_env_file(
    identity: &Identity,
    config: &PortConfig,
    leases: &[Lease],
) -> Result<()> {
    let path = identity.repo_root.join(ENV_FILE);
    let mut content = String::from("# Generated by portpool. Do not edit.\n");
    for (key, value) in env_pairs(config, identity, leases) {
        content.push_str(&key);
        content.push('=');
        content.push_str(&value);
        content.push('\n');
    }
    fs::write(&path, content).with_context(|| format!("failed to write {}", path.display()))?;
    Ok(())
}
```

`App::env_pairs` becomes:

```rust
pub(crate) fn env_pairs(
    config: &PortConfig,
    identity: &Identity,
    leases: &[Lease],
) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for lease in leases {
        if let Some(service) = config.services.get(&lease.service_name) {
            pairs.push((service.env.clone(), lease.host_port.to_string()));
        }
    }
    pairs.push((
        "COMPOSE_PROJECT_NAME".to_string(),
        identity.compose_project_name.clone(),
    ));
    pairs
}
```

In `src/main.rs`, every existing reference to `app.write_env(...)` becomes `env::write_env_file(&app.identity, &app.config, ...)`. Every reference to `app.env_pairs(...)` becomes `env::env_pairs(&app.config, &app.identity, ...)`.

The internal `App::setup` and `App::ensure_setup` callers of `self.write_env(...)` also flip to `env::write_env_file(&self.identity, &self.config, ...)`. (Even though `App` still lives in `main.rs` after this task, this is the right time to do the swap — extracting `env.rs` is the trigger.)

`App::write_env` and `App::env_pairs` methods are deleted.

- [ ] **Step 6.1: Create `src/env.rs`**

File header:

```rust
use crate::config::PortConfig;
use crate::identity::Identity;
use crate::lease::Lease;
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;
```

`pub(crate)` items: `const ENV_FILE`, `fn write_env_file`, `fn env_pairs`, `fn ensure_gitignore`, `fn shell_quote`.

- [ ] **Step 6.2: Update `src/main.rs`**

Add:

```rust
mod env;

use crate::env::{ENV_FILE, ensure_gitignore, shell_quote};
```

Update `App::setup`, `App::ensure_setup`, `run_compose`, `Commands::Env` arm, and any other place that previously called `self.write_env(...)` / `app.write_env(...)` / `app.env_pairs(...)` to use the new free functions.

Delete the moved items.

- [ ] **Step 6.3: VERIFY**

(`.portpool.env` content must remain byte-identical — the smoke-test masks ports but compares the literal `COMPOSE_PROJECT_NAME=…` and `PORT=…` keys and the leading comment line.)

- [ ] **Step 6.4: Commit**

```bash
git add src/env.rs src/main.rs
git commit -m "refactor(m1): extract env writer module"
```

---

## Task 7: Extract `src/compose.rs` with new signature

**Files:**
- Create: `src/compose.rs`
- Modify: `src/main.rs`

**Items to move:** `fn run_compose`. **Signature change:** `(&App, &[Lease], &[String]) -> Result<i32>` → `(&Identity, &[String]) -> Result<i32>`. Body no longer writes env; callers do.

- [ ] **Step 7.1: Create `src/compose.rs`**

```rust
use crate::env::ENV_FILE;
use crate::identity::Identity;
use anyhow::{Context, Result};
use std::process::{Command, Stdio};

pub(crate) fn run_compose(identity: &Identity, args: &[String]) -> Result<i32> {
    let env_file = identity.repo_root.join(ENV_FILE);
    let mut command = Command::new("docker");
    command
        .arg("compose")
        .arg("--project-name")
        .arg(&identity.compose_project_name)
        .arg("--env-file")
        .arg(env_file)
        .args(args)
        .current_dir(&identity.repo_root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let status = command.status().context("failed to run docker compose")?;
    Ok(status.code().unwrap_or(1))
}
```

- [ ] **Step 7.2: Update `src/main.rs` — `Commands::Compose` arm**

Replace the existing arm body so the env file is written before invoking compose, then call the new `run_compose`:

```rust
Commands::Compose { args } => {
    if args.is_empty() {
        bail!("missing docker compose command");
    }
    let app = App::load(&cwd)?;
    let _leases = app.ensure_setup()?;
    let code = run_compose(&app.identity, &args)?;
    Ok(ExitCode::from(code as u8))
}
```

- [ ] **Step 7.3: Update `src/main.rs` — `cmd_kill` docker branch**

Inside `cmd_kill`, the `if docker { … }` block currently fetches leases and calls `run_compose(app, &leases, &args)`. Replace with:

```rust
if docker {
    let args = vec!["down".to_string()];
    let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
    env::write_env_file(&app.identity, &app.config, &leases)?;
    let code = run_compose(&app.identity, &args)?;
    if code != 0 {
        bail!("docker compose down exited with status {code}");
    }
}
```

This preserves the previous side-effect (env file refreshed before compose runs) without coupling `compose.rs` to `app.rs` or `env.rs`.

- [ ] **Step 7.4: Add module declaration and `use` in `src/main.rs`**

```rust
mod compose;

use crate::compose::run_compose;
```

Delete the old `fn run_compose` body from `main.rs`.

- [ ] **Step 7.5: VERIFY**

(The smoke baseline does not exercise `compose up/down` because the test environment has no Docker. The smoke-test passing here means no compile/clippy regression. Manual: `cargo run -- compose ps` in a fresh test dir should still produce the expected docker-compose invocation; not part of smoke, but worth a one-shot manual check if time permits.)

- [ ] **Step 7.6: Commit**

```bash
git add src/compose.rs src/main.rs
git commit -m "refactor(m1): extract compose runner with leaner signature"
```

---

## Task 8: Extract `src/app.rs`

**Files:**
- Create: `src/app.rs`
- Modify: `src/main.rs`

**Items to move:** `struct App`, `impl App` (only `load`, `setup`, `ensure_setup` — `write_env` and `env_pairs` were already removed in Task 6).

- [ ] **Step 8.1: Create `src/app.rs`**

```rust
use crate::config::PortConfig;
use crate::env;
use crate::identity::Identity;
use crate::lease::{Lease, LeaseDb};
use anyhow::Result;
use std::path::Path;

pub(crate) struct App {
    pub(crate) identity: Identity,
    pub(crate) config: PortConfig,
    pub(crate) db: LeaseDb,
}

impl App {
    pub(crate) fn load(cwd: &Path) -> Result<Self> {
        let identity = Identity::detect(cwd)?;
        let config = PortConfig::load(&identity.repo_root)?;
        let db = LeaseDb::open()?;
        Ok(Self {
            identity,
            config,
            db,
        })
    }

    pub(crate) fn setup(&self) -> Result<Vec<Lease>> {
        self.db.init()?;
        let mut leases = Vec::new();
        for (service_name, service) in &self.config.services {
            let lease = self.db.get_or_claim(
                &self.identity,
                service_name,
                service.target,
                service.protocol(),
            )?;
            leases.push(lease);
        }
        env::write_env_file(&self.identity, &self.config, &leases)?;
        env::ensure_gitignore(&self.identity.repo_root)?;
        Ok(leases)
    }

    pub(crate) fn ensure_setup(&self) -> Result<Vec<Lease>> {
        let leases = self.db.leases_for_worktree(&self.identity.worktree_id)?;
        if leases.len() == self.config.services.len() {
            env::write_env_file(&self.identity, &self.config, &leases)?;
            return Ok(leases);
        }
        self.setup()
    }
}
```

Fields `identity`, `config`, `db` are `pub(crate)` because the command layer reads them (e.g., `app.identity.worktree_id`, `app.db.all_leases()`).

- [ ] **Step 8.2: Update `src/main.rs`**

Add:

```rust
mod app;

use crate::app::App;
```

Delete the `struct App` and `impl App` blocks from `main.rs`. Drop the `BTreeMap`, `Path`, and `PathBuf` imports if now unused (some may still be referenced by remaining functions).

- [ ] **Step 8.3: VERIFY**

- [ ] **Step 8.4: Commit**

```bash
git add src/app.rs src/main.rs
git commit -m "refactor(m1): extract app orchestration module"
```

---

## Task 9: Extract `src/commands/` tree

**Files:**
- Create: `src/commands/mod.rs`
- Create: `src/commands/init.rs`
- Create: `src/commands/setup.rs`
- Create: `src/commands/env.rs`
- Create: `src/commands/run.rs`
- Create: `src/commands/compose.rs`
- Create: `src/commands/status.rs`
- Create: `src/commands/ps.rs`
- Create: `src/commands/kill.rs`
- Create: `src/commands/release.rs`
- Create: `src/commands/clean.rs`
- Create: `src/commands/update.rs`
- Modify: `src/main.rs`

`main.rs` currently holds `fn cmd_init`, `fn cmd_status`, `fn cmd_kill`, `fn cmd_clean`, `fn cmd_update`, `fn print_setup`, `fn print_processes`, `fn run_with_env`, `fn confirm`, `fn truncate`, plus inline arm bodies in `run()` for `Setup`, `Env`, `Run`, `Compose`, `Ps`, `Release`. All move into `commands/`.

- [ ] **Step 9.1: Create `src/commands/mod.rs`**

Holds the shared helpers `confirm` and `truncate`, and declares the per-command submodules. (`mod env;` inside `commands/mod.rs` introduces `commands::env`, distinct from the top-level `crate::env`. Both are reachable.)

```rust
pub(crate) mod clean;
pub(crate) mod compose;
pub(crate) mod env;
pub(crate) mod init;
pub(crate) mod kill;
pub(crate) mod ps;
pub(crate) mod release;
pub(crate) mod run;
pub(crate) mod setup;
pub(crate) mod status;
pub(crate) mod update;

use anyhow::Result;
use std::io::{self, Write};

pub(crate) fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(input.trim(), "y" | "Y" | "yes" | "YES"))
}

pub(crate) fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_string()
    } else if max <= 1 {
        value.chars().take(max).collect()
    } else {
        let prefix: String = value.chars().take(max - 1).collect();
        format!("{prefix}…")
    }
}
```

- [ ] **Step 9.2: Create `src/commands/init.rs`**

```rust
use crate::config::CONFIG_FILE;
use crate::env::ensure_gitignore;
use crate::identity::Identity;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

pub(crate) fn cmd_init(cwd: &Path) -> Result<()> {
    let identity = Identity::detect(cwd)?;
    let path = identity.repo_root.join(CONFIG_FILE);
    if path.exists() {
        bail!("{} already exists", path.display());
    }
    let sample = r#"services:
  web:
    target: 3000
    env: PORT

  api:
    target: 8080
    env: API_PORT
"#;
    fs::write(&path, sample).with_context(|| format!("failed to write {}", path.display()))?;
    ensure_gitignore(&identity.repo_root)?;
    println!("Created {}", path.display());
    Ok(())
}
```

- [ ] **Step 9.3: Create `src/commands/setup.rs`**

Holds `cmd_setup` (orchestration that was inline in `run()`) and `print_setup`.

```rust
use crate::app::App;
use crate::env::ENV_FILE;
use crate::lease::Lease;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_setup(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.setup()?;
    print_setup(&app, &leases);
    Ok(())
}

fn print_setup(app: &App, leases: &[Lease]) {
    println!(
        "Portpool setup complete for {} / {}",
        app.identity.repo_name, app.identity.worktree_name
    );
    println!();
    println!("{:<18} {:<12} {:<8} TARGET", "SERVICE", "ENV", "HOST");
    for lease in leases {
        let env = app
            .config
            .services
            .get(&lease.service_name)
            .map(|service| service.env.as_str())
            .unwrap_or("-");
        println!(
            "{:<18} {:<12} {:<8} {}",
            lease.service_name, env, lease.host_port, lease.target_port
        );
    }
    println!();
    println!("Docker project:");
    println!("{}", app.identity.compose_project_name);
    println!();
    println!("Generated:");
    println!("{ENV_FILE}");
}
```

- [ ] **Step 9.4: Create `src/commands/env.rs`**

```rust
use crate::app::App;
use crate::env::{env_pairs, shell_quote};
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_env(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.ensure_setup()?;
    for (key, value) in env_pairs(&app.config, &app.identity, &leases) {
        println!("export {}={}", key, shell_quote(&value));
    }
    Ok(())
}
```

- [ ] **Step 9.5: Create `src/commands/run.rs`**

```rust
use crate::app::App;
use crate::env::env_pairs;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) fn cmd_run(cwd: &Path, command: &[String]) -> Result<i32> {
    if command.is_empty() {
        bail!("missing command after --");
    }
    let app = App::load(cwd)?;
    let leases = app.ensure_setup()?;
    let env = env_pairs(&app.config, &app.identity, &leases);
    run_with_env(command, &env)
}

fn run_with_env(command: &[String], env: &[(String, String)]) -> Result<i32> {
    let mut child = Command::new(&command[0]);
    child.args(&command[1..]);
    for (key, value) in env {
        child.env(key, value);
    }
    let status = child
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("failed to run {}", command[0]))?;
    Ok(status.code().unwrap_or(1))
}
```

- [ ] **Step 9.6: Create `src/commands/compose.rs`**

```rust
use crate::app::App;
use crate::compose::run_compose;
use anyhow::{Result, bail};
use std::path::Path;

pub(crate) fn cmd_compose(cwd: &Path, args: &[String]) -> Result<i32> {
    if args.is_empty() {
        bail!("missing docker compose command");
    }
    let app = App::load(cwd)?;
    let _leases = app.ensure_setup()?;
    run_compose(&app.identity, args)
}
```

- [ ] **Step 9.7: Create `src/commands/status.rs`**

```rust
use crate::app::App;
use crate::commands::truncate;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_status(cwd: &Path, all: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = if all {
        app.db.all_leases()?
    } else {
        app.db.leases_for_worktree(&app.identity.worktree_id)?
    };

    if leases.is_empty() {
        println!("No leases found");
        return Ok(());
    }

    println!(
        "{:<18} {:<18} {:<8} {:<9} {:<8} OWNER",
        "WORKTREE", "SERVICE", "HOST", "TARGET", "STATUS"
    );
    for lease in leases {
        let owner = port_owner(lease.host_port, &lease.protocol)?;
        let status = match &owner {
            Some(owner) if owner.known => "active",
            Some(_) => "occupied",
            None => "free",
        };
        println!(
            "{:<18} {:<18} {:<8} {:<9} {:<8} {}",
            truncate(&lease.worktree_name, 18),
            truncate(&lease.service_name, 18),
            lease.host_port,
            lease.target_port,
            status,
            owner
                .map(|owner| owner.display())
                .unwrap_or_else(|| "-".to_string())
        );
    }
    Ok(())
}
```

- [ ] **Step 9.8: Create `src/commands/ps.rs`**

```rust
use crate::app::App;
use crate::commands::truncate;
use crate::lease::Lease;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_ps(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
    print_processes(&leases)
}

fn print_processes(leases: &[Lease]) -> Result<()> {
    if leases.is_empty() {
        println!("No leases found");
        return Ok(());
    }
    println!("{:<18} {:<8} OWNER", "SERVICE", "PORT");
    for lease in leases {
        let owner = port_owner(lease.host_port, &lease.protocol)?;
        println!(
            "{:<18} {:<8} {}",
            truncate(&lease.service_name, 18),
            lease.host_port,
            owner
                .map(|owner| owner.display())
                .unwrap_or_else(|| "-".to_string())
        );
    }
    Ok(())
}
```

- [ ] **Step 9.9: Create `src/commands/kill.rs`**

```rust
use crate::app::App;
use crate::commands::confirm;
use crate::compose::run_compose;
use crate::env::write_env_file;
use crate::lease::Lease;
use crate::process::{kill_pid, port_owner};
use anyhow::{Result, bail};
use std::path::Path;

pub(crate) fn cmd_kill(
    cwd: &Path,
    service: Option<&str>,
    docker: bool,
    yes: bool,
) -> Result<()> {
    let app = App::load(cwd)?;
    let docker = docker; // arg already collapses --all into docker upstream
    let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
    let leases: Vec<Lease> = leases
        .into_iter()
        .filter(|lease| {
            service
                .map(|name| name == lease.service_name)
                .unwrap_or(true)
        })
        .collect();

    if leases.is_empty() && !docker {
        println!("Nothing to kill");
        return Ok(());
    }

    let mut owners = Vec::new();
    for lease in &leases {
        if let Some(owner) = port_owner(lease.host_port, &lease.protocol)? {
            owners.push((lease.clone(), owner));
        }
    }

    if owners.is_empty() && !docker {
        println!("No active host processes found");
        return Ok(());
    }

    if !yes {
        println!("About to stop:");
        for (lease, owner) in &owners {
            println!(
                "  {:<18} localhost:{:<6} {}",
                lease.service_name,
                lease.host_port,
                owner.display()
            );
        }
        if docker {
            println!(
                "  docker compose project {}",
                app.identity.compose_project_name
            );
        }
        if !confirm("Continue? [y/N] ")? {
            println!("Aborted");
            return Ok(());
        }
    }

    for (_, owner) in owners {
        kill_pid(owner.pid)?;
    }
    if docker {
        let args = vec!["down".to_string()];
        let all_leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
        write_env_file(&app.identity, &app.config, &all_leases)?;
        let code = run_compose(&app.identity, &args)?;
        if code != 0 {
            bail!("docker compose down exited with status {code}");
        }
    }
    Ok(())
}
```

- [ ] **Step 9.10: Create `src/commands/release.rs`**

```rust
use crate::app::App;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_release(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let released = app.db.release_worktree(&app.identity.worktree_id)?;
    println!(
        "Released {released} lease(s) for {}",
        app.identity.worktree_name
    );
    Ok(())
}
```

- [ ] **Step 9.11: Create `src/commands/clean.rs`**

```rust
use crate::app::App;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_clean(cwd: &Path, all: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = if all {
        app.db.all_leases()?
    } else {
        app.db.leases_for_worktree(&app.identity.worktree_id)?
    };
    let mut removed = 0;
    for lease in leases {
        if port_owner(lease.host_port, &lease.protocol)?.is_none() {
            removed += app.db.delete_lease(&lease)?;
        }
    }
    println!("Removed {removed} stale lease(s)");
    Ok(())
}
```

- [ ] **Step 9.12: Create `src/commands/update.rs`**

```rust
use crate::lease::state_dir;
use anyhow::Result;

pub(crate) fn cmd_update(check: bool) -> Result<()> {
    let metadata = state_dir()?.join("install.json");
    if !metadata.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }
    if check {
        println!("Update checks are not wired to a release endpoint in this development build.");
    } else {
        println!("Self-update is not wired to a release endpoint in this development build.");
    }
    Ok(())
}
```

- [ ] **Step 9.13: VERIFY**

(Do not yet update `main.rs` to call into the new modules. The new files compile as a parallel tree; `main.rs` still has its inline definitions. `cargo build` should succeed; you may see `unused module` warnings — that's the next step. To suppress for this verification only, add `#[allow(dead_code)]` to `commands/mod.rs`'s module declarations, OR skip this verify and combine with Step 9.14.)

**Recommended:** skip Step 9.13 and proceed directly to Step 9.14.

- [ ] **Step 9.14: Cut `src/main.rs` over to call the new command functions**

Add at the top:

```rust
mod commands;
```

Replace `run()` so each match arm calls into the new command function. The full new `run()`:

```rust
fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir().context("failed to read current directory")?;

    match cli.command {
        Commands::Init => {
            commands::init::cmd_init(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Setup => {
            commands::setup::cmd_setup(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Env => {
            commands::env::cmd_env(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Run { command } => {
            let code = commands::run::cmd_run(&cwd, &command)?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Compose { args } => {
            let code = commands::compose::cmd_compose(&cwd, &args)?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Status { all } => {
            commands::status::cmd_status(&cwd, all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Ps => {
            commands::ps::cmd_ps(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Kill { service, docker, all, yes } => {
            commands::kill::cmd_kill(&cwd, service.as_deref(), docker || all, yes)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Release => {
            commands::release::cmd_release(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Clean { all } => {
            commands::clean::cmd_clean(&cwd, all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Update { check } => {
            commands::update::cmd_update(check)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
```

Delete the now-orphaned `fn cmd_init`, `fn cmd_status`, `fn cmd_kill`, `fn cmd_clean`, `fn cmd_update`, `fn print_setup`, `fn print_processes`, `fn run_with_env`, `fn confirm`, `fn truncate` from `main.rs`.

Drop top-level `use` lines for items that are no longer referenced from `main.rs`:
- `crate::app::App` is no longer used directly — `run()` only references `Commands::*`. Remove it.
- `crate::config::*`, `crate::env::*`, `crate::identity::Identity`, `crate::lease::*`, `crate::process::*`, `crate::compose::*` likely all unused at the top level now. Remove them.
- Keep only what `Cli`/`Commands`/`main`/`run` actually need: `anyhow::{Context, Result}`, `clap::{Parser, Subcommand}`, `std::process::ExitCode`.

- [ ] **Step 9.15: VERIFY**

- [ ] **Step 9.16: Commit**

```bash
git add src/commands src/main.rs
git commit -m "refactor(m1): extract command layer into per-command modules"
```

---

## Task 10: Final cleanup and acceptance check

**Files:**
- Modify (if needed): `src/main.rs`
- No other changes.

- [ ] **Step 10.1: Verify `src/main.rs` line count**

```bash
wc -l src/main.rs
```

Expected: < 100 lines.

If `main.rs` is over 100 lines, inspect for any leftover code that should have been moved. The most likely remainder is the `Cli` and `Commands` enum (~60 lines including doc-strings), plus `main` (~10 lines) and `run` (~50 lines). If under 130 lines but over 100, acceptance criterion is missed — extract `Cli`/`Commands` to a `cli.rs` module:

```rust
mod cli;

use crate::cli::{Cli, Commands};
```

Move both structs into `src/cli.rs` with `pub(crate)` visibility on `Cli`, `Commands`, and every variant field. Then re-verify wc -l.

- [ ] **Step 10.2: Verify no `pub` items (only `pub(crate)`)**

```bash
grep -rn "^pub " src/
```

Expected: empty output.

If any `pub` items are present, change to `pub(crate)`. Re-VERIFY.

- [ ] **Step 10.3: Verify per-file size budget**

```bash
wc -l src/*.rs src/commands/*.rs
```

Expected: no single file exceeds 250 lines.

If any file exceeds 250 lines, **stop and report** — the spec contract is broken; the user must decide whether to split the file or revise the budget. Do not silently split.

- [ ] **Step 10.4: Full acceptance run**

```bash
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
bash scripts/smoke.sh
wc -l src/*.rs src/commands/*.rs
```

Every step must exit 0; final `wc -l` must satisfy `main.rs < 100` and all other files ≤ 250.

- [ ] **Step 10.5: Commit any leftover cleanup**

```bash
git status
# if there are changes:
git add src
git commit -m "refactor(m1): final main.rs cleanup"
```

If there are no changes after Step 10.4, skip the commit.

---

## Self-Review

**Spec coverage:**

| Spec item | Task |
|---|---|
| Module map (17 files) | Tasks 2–9 |
| Visibility convention (`pub(crate)`) | Task 10.2 |
| `App` no longer owns env rendering | Task 6 |
| `compose::run_compose` new signature | Task 7 |
| `cmd_release` owns its output | Task 9.10 |
| Smoke-test harness + baseline | Task 1 |
| `cargo build/clippy/fmt --check` pass | Universal verification block |
| `main.rs` < 100 lines | Task 10.1 |
| No module > 250 lines | Task 10.3 |
| Deferred findings NOT fixed | Implicit — no task touches `ensure_setup` lease-name check, double-`init`, or `PortOwner.known` |
| `Cargo.toml` unchanged | Implicit — no task modifies it |
| CLI surface unchanged | Implicit — `Cli`/`Commands` untouched |

**Placeholder scan:** None. Every code block is complete.

**Type consistency:** `Identity`, `Lease`, `LeaseDb`, `PortConfig`, `ServiceConfig`, `PortOwner`, `App` — names match across all tasks. `env::write_env_file` and `env::env_pairs` signatures match between Task 6 (definition) and Tasks 8, 9.4, 9.5, 9.9 (callers).

---

## Execution

Per the extended-superpowers-workflow override, execute via subagent-driven-development.
