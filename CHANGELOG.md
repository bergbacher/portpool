# Changelog

All notable changes to Portpool will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Nothing yet.

## [1.1.0] — 2026-05-19

Two additive milestones: `.ports.yml` now supports computed env vars, and both `install.sh` and `portpool update` surface release notes automatically. Backward compatible — existing `.ports.yml` files and existing install flows keep working unchanged.

### Added

- **Computed env vars in `.ports.yml`** — optional top-level `env:` block whose entries map an env-var name to a `${VAR}` template referencing port-var names (any value declared under `services[*].env`) or the literal `COMPOSE_PROJECT_NAME`. Templates resolve at `portpool setup`; resolved values land in `.portpool.env` after `COMPOSE_PROJECT_NAME` and propagate through `portpool run`, `portpool compose`, and `portpool env` with no per-command change. Validation in `PortConfig::load` is fail-fast: empty/invalid keys, port-var collisions, reserved `COMPOSE_PROJECT_NAME`, malformed templates, and undefined references all bail at setup with an actionable message. See [docs/config.md](docs/config.md) "Computed env" for the full syntax.
- **`portpool changelog [<version>] [--since <ver>] [--all]`** — prints release notes from the published `CHANGELOG.md`. Default prints the currently-installed version's section; `<version>` positional targets a specific release; `--since <ver>` prints every release strictly newer than `<ver>`, newest first; `--all` prints the file verbatim (including `[Unreleased]`). Source: `raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md`, where `(repo, tag)` resolves from `~/.local/state/portpool/install.json`, the `PORTPOOL_REPO` env var, or a compiled-in default.
- **Post-update release-notes display** — `portpool update` now prints every release section strictly newer than the previously-installed version after a successful self-update. Network failures degrade to a one-line note (`(could not fetch release notes — run 'portpool changelog' later)`) so a flaky connection cannot retroactively fail a successful update.
- **Post-install release-notes display** — `install.sh` calls `portpool changelog` as its final step so fresh installs end with the just-installed version's notes on stdout. Failure is non-fatal (`|| true`).

### Architecture

- New module `src/changelog.rs` — Keep-A-Changelog parser, version selectors (`select_version`, `select_since`), SemVer-component `compare`, renderer, raw.githubusercontent.com fetcher, and `fetch_and_show_since` orchestrator. Pure-logic functions and one I/O function (`fetch_changelog`) are cleanly separated.
- `portpool changelog` dispatcher lives in `src/commands/changelog.rs`; resolves `(repo, tag)` via a three-step fallback chain (`install.json` → `PORTPOOL_REPO` → compiled default).
- Test suite grew from 49 → 113 (100 unit, 13 integration). `changelog.rs` alone adds 27 unit tests covering parser edge cases (em-dash / en-dash / hyphen separators, footer link refs, `[Unreleased]` filtering, v-prefix normalization).

## [1.0.0] — 2026-05-17

The first stable release.

### Added

- `portpool init` — creates a starter `.ports.yml` in the current Git repository.
- `portpool setup` — detects the Git repo + worktree, allocates or reuses stable host ports from the `30000–59999` range, writes `.portpool.env`, and ensures the env file is gitignored.
- `portpool env` — prints shell exports for the current worktree.
- `portpool run -- <command>` — runs a command with the worktree's port env injected.
- `portpool compose <args…>` — wraps `docker compose` with the correct `--project-name` and `--env-file`.
- `portpool status [--all]` — shows leases with `active` / `stale` labels.
- `portpool ps` — shows host processes using the worktree's assigned ports.
- `portpool kill [service] [--docker] [--all] [--yes]` — kills host processes (and optionally the Compose project) for the worktree, with a clear confirmation prompt showing what's about to be stopped.
- `portpool release` — releases the worktree's leases without killing any process.
- `portpool clean [--all]` — removes leases whose host port has no listener.
- `portpool forget [worktree-name] [--yes]` — interactive picker (or non-interactive by name) for removing all leases of one or more worktrees. Uses an embedded multi-select TUI; non-interactive failure on piped stdin gives an actionable error.
- `portpool update [--check]` — self-update from GitHub Releases when installed via `install.sh`. Reads `~/.local/state/portpool/install.json`, queries the GH Releases API, downloads the platform artifact, verifies SHA256, atomically replaces the binary (`fs::rename` on Unix), and rewrites the install metadata. Refuses to install on checksum mismatch.
- `portpool uninstall [--yes]` — removes the local state directory (`~/.local/state/portpool`) and, when `install.json` marks the install as managed, the binary itself. Refuses to touch the binary for unmanaged installs (Homebrew, `cargo install`, etc.) and points at the package manager instead.

### Distribution

- GitHub Releases-based binary distribution: `x86_64` and `aarch64` builds for both `unknown-linux-gnu` and `apple-darwin`, with SHA256 checksums attached to each release.
- `install.sh` at the repo root: POSIX-sh installer that detects platform, fetches the latest release via the GitHub API, verifies the checksum, installs to `~/.local/bin/portpool`, and writes `~/.local/state/portpool/install.json`.
- `.github/workflows/release.yml`: tag-triggered (`v*`) matrix build + release publication.
- `PORTPOOL_REPO=other-owner/portpool` env var in `install.sh` enables installs from forks.

### Architecture

- Codebase organized into focused modules: `identity`, `config`, `lease`, `env`, `process`, `compose`, `update`, `app`, `cli`, and one file per subcommand under `commands/`. All cross-module items use `pub(crate)`; no `pub` items.
- 49 tests: 41 unit (`#[cfg(test)] mod tests` blocks per module) and 8 integration tests in `tests/lifecycle.rs` exercising the compiled binary. CI runs format/clippy/shellcheck/test on Linux + macOS + Windows.

### Documentation

- [README.md](README.md): install + example walkthrough, macOS Gatekeeper note, Windows fallback (`cargo install --path .`).
- [docs/architecture.md](docs/architecture.md): module map, dependency flow, verification approach.
- [docs/commands.md](docs/commands.md): per-command reference.
- [docs/config.md](docs/config.md): `.ports.yml` schema.
- [SKILL.md](SKILL.md): companion `portpool-repo-prep` skill for preparing repos.

### Not in v1.0.0

The following are deferred to a future release (see [concept.md](concept.md) "Out Of Scope For V1"):

- Background daemon
- Automatic proxying
- Direct Docker API integration
- Full TUI monitor
- Remote / team-shared port coordination
- Windows installer (CI keeps building Windows binaries; `cargo install --path .` is the supported path)
- Code signing / notarization (macOS Gatekeeper requires a one-time `xattr -d com.apple.quarantine` on first run)
- "Orphan" port detection in `portpool status` (listeners on dynamic-range ports that have no lease)

[Unreleased]: https://github.com/bergbacher/portpool/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/bergbacher/portpool/releases/tag/v1.1.0
[1.0.0]: https://github.com/bergbacher/portpool/releases/tag/v1.0.0
