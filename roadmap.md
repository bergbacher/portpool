# Portpool Roadmap

Scope: everything required to ship a stable **v1.0.0**.

Milestones are sequenced. Each one is independently shippable. Items explicitly deferred beyond v1 (background daemon, automatic proxying, deep Docker API integration, TUI monitor, remote/team-shared coordination, Windows-first self-update) stay in [`concept.md`](concept.md) under "Out Of Scope For V1" and are not duplicated here.

Target platforms for v1: **macOS + Linux** (x86_64 and arm64). Windows continues to build in CI but is not first-class for installer or self-update.

---

## M1 — Modularize codebase

**Status:** shipped 2026-05-16

**Goal:** split `src/main.rs` (currently ~950 lines) into modules matching [`docs/architecture.md`](docs/architecture.md). Pure refactor, no behavior change.

**Deliverables:**

- `src/identity.rs` — repo and worktree detection, Compose project-name hashing
- `src/config.rs` — `.ports.yml` load and parse
- `src/lease.rs` — SQLite store, allocation, release, clean
- `src/env.rs` — `.portpool.env` rendering
- `src/process.rs` — `lsof`-based inspector and TCP/UDP free-port probe
- `src/compose.rs` — `docker compose` wrapper
- `src/commands/{init,setup,env,run,compose,status,ps,kill,release,clean,update}.rs` — one file per subcommand
- `src/main.rs` — thin `clap` entry point

**Done when:** `cargo build`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check` pass; manual smoke test on a sample repo shows identical behavior to pre-refactor.

---

## M2 — Test foundation

**Status:** shipped 2026-05-17

**Goal:** cover the refactored modules with unit and targeted integration tests so future milestones can refactor safely.

**Deliverables:**

- Unit tests:
  - identity hashing (deterministic across runs, distinct for distinct worktrees)
  - port allocator (stability across reruns, dynamic-range respected, conflict avoidance)
  - env writer rendering (idempotent, key ordering, quoting)
  - `.ports.yml` parsing edge cases (missing fields, unknown fields, invalid ports)
- Integration tests:
  - tempdir + ephemeral SQLite
  - end-to-end `setup → status → release → clean` round-trip
- No Docker end-to-end tests in v1 (too slow and flaky for CI gate)

**Done when:** meaningful coverage on modules from M1; CI green on Linux and macOS.

---

## M3 — Command polish

**Status:** shipped 2026-05-17

**Goal:** close the interactive list-and-delete TODO and sharpen rough edges before distribution.

**Deliverables:**

- Interactive list-and-delete: extend `portpool clean` with `--interactive` (or add `portpool forget`) — user picks repo+worktree entries to remove from a printed list
- `portpool status` output: tabular alignment, clearer `stale` / `active` / `orphan` labels
- `portpool kill` confirmation: standardized prompt, audit `--yes` edge cases
- Error-message pass: every `bail!` and `anyhow!` reads as a user-facing message
- Delete the corresponding entry from `TODO.md`

**Done when:** interactive delete works on a worktree with multiple stale entries; manual UX walkthrough on a fresh worktree feels smooth.

---

## M4 — Distribution and self-update

**Status:** shipped 2026-05-17

**Goal:** close the installer TODO with a GitHub-only release pipeline and a working `portpool update`.

**Deliverables:**

- `.github/workflows/release.yml`: on `v*` tag push, build `x86_64` and `aarch64` for `linux-gnu` and `apple-darwin`, generate SHA256 checksums, attach to the GitHub Release
- `install.sh` at repo root: detect OS and arch, fetch the latest release via GitHub API, verify checksum, install to `~/.local/bin/portpool`, write `~/.local/state/portpool/install.json`
- `portpool update`: read `install.json`, query GitHub Releases API, download the matching artifact, verify checksum, atomic replace (rename-over)
- README: curl install command pointing at `raw.githubusercontent.com/<owner>/portpool/main/install.sh`. No custom domain.
- Windows: CI keeps building; README documents `cargo install --path .` as the supported path. No installer.
- Delete the corresponding entry from `TODO.md`

**Done when:** a fresh macOS or Linux box can run `curl … | bash`, then `portpool setup`, then `portpool update`, and the binary is atomically replaced with the next release.

---

## M5 — Release v1.0.0

**Status:** prepared 2026-05-17 — awaiting user approval to tag and push

**Goal:** tag and publish v1.0.0.

**Deliverables:**

- `CHANGELOG.md` in Keep-A-Changelog format, seeded with v1.0.0 entries
- README polish: short asciinema cast or screenshot of `portpool setup` and `portpool status`
- Pre-release verification: install on a clean macOS and a clean Linux environment, run the typical workflow from [`README.md`](README.md)
- Tag `v1.0.0`, watch the release workflow run, smoke-test `curl | bash` against the published release

**Done when:** `curl -fsSL https://raw.githubusercontent.com/<owner>/portpool/main/install.sh | bash` produces a working `portpool` on a fresh machine.

---

## M6 — Computed env vars

**Status:** shipped 2026-05-18

**Goal:** lift composite-URL boilerplate out of consumer shell scripts by allowing `.ports.yml` to declare templated env vars resolved against allocated ports.

**Deliverables:**

- Optional top-level `env:` block in `.ports.yml` with `${VAR}` template syntax
- Template namespace: `services[*].env` + the literal `COMPOSE_PROJECT_NAME`
- Validation in `PortConfig::load`: empty/invalid keys, port-var collisions, reserved CPN, malformed templates, undefined references — all fail-fast at setup
- Resolution in `env_pairs()`: computed vars appended after CPN, alphabetical by key
- `portpool run` / `portpool compose` / `portpool env` inherit resolved values via existing `env_pairs()` path — no per-command changes
- `portpool init` template includes a commented `env:` example
- Docs: `docs/config.md`, `README.md`, `concept.md` updated

**Done when:** an existing `.ports.yml` without an `env:` block continues to work unchanged; a `.ports.yml` with composite URLs in `env:` produces a `.portpool.env` that, when sourced, gives a consumer everything its app needs with no per-repo shell helper.

---

## M7 — Installer + update changelog UX

**Status:** shipped 2026-05-18

**Goal:** surface the relevant CHANGELOG section(s) automatically after `install.sh` and `portpool update`, and expose the same data on demand as `portpool changelog`.

**Deliverables:**

- New module `src/changelog.rs`: HTTP fetcher, Keep-A-Changelog parser, version-range selectors, renderer.
- New `portpool changelog [<version>] [--since <ver>] [--all]` subcommand.
- Post-update inline display in `portpool update` showing every section strictly newer than the old installed version.
- `install.sh` calls `portpool changelog` as its final step.
- Fetch failure (offline, rate-limited, file moved) degrades to a one-line note; install and update remain successful.
- `docs/commands.md` gains a `portpool changelog` entry.

**Done when:** a fresh install via `install.sh` ends with the new version's CHANGELOG section printed to stdout; `portpool update` after a self-update prints all intervening release sections; `portpool changelog --all` prints the full file.

---

## Conventions

- Each milestone is its own brainstorm → spec → plan → implementation cycle, run through the extended superpowers workflow.
- Milestone status is tracked inline on the `Status:` line of each milestone (`planned` / `in-progress` / `shipped YYYY-MM-DD`).
- v2-and-later ideas stay in [`concept.md`](concept.md) under "Out Of Scope For V1". This file is the v1 finish line only.
