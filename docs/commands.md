# Commands

This document describes the v1 command surface.

## `portpool init`

Creates a starter `.ports.yml` in the current Git repository.

It should not overwrite an existing config.

## `portpool setup`

Prepares the current worktree for local development.

Responsibilities:

- detect the Git repo and worktree
- read `.ports.yml`
- allocate or reuse stable host ports
- resolve any computed env vars declared in the `env:` block of `.ports.yml`
- write `.portpool.env` (port vars + `COMPOSE_PROJECT_NAME` + resolved computed vars)
- ensure `.portpool.env` is ignored by Git
- print assigned services and the Docker Compose project name

This is the command intended to run after creating a worktree and installing dependencies:

```bash
pnpm install
portpool setup
```

## `portpool env`

Prints shell exports for the current worktree, including any computed env vars declared in `.ports.yml`.

Example:

```bash
eval "$(portpool env)"
pnpm dev
```

## `portpool run -- <command>`

Runs a command with the current worktree's generated env injected, including any computed env vars declared in `.ports.yml`.

Example:

```bash
portpool run -- pnpm dev
```

## `portpool compose <args...>`

Wraps Docker Compose with the correct project name and env file. The env file includes any computed env vars declared in `.ports.yml`.

Example:

```bash
portpool compose up
```

Internally this maps to:

```bash
docker compose \
  --project-name <repo-worktree-hash> \
  --env-file .portpool.env \
  up
```

## `portpool status`

Shows leases and whether the assigned host ports are currently active.

With `--all`, shows all known worktrees.

## `portpool ps`

Shows host processes using the current worktree's assigned ports.

## `portpool kill [service]`

Kills host processes using this worktree's assigned ports.

Examples:

```bash
portpool kill web
portpool kill --all --yes
portpool kill --docker
```

By default this should ask for confirmation. `--yes` is for scripts.

## `portpool release`

Deletes this worktree's leases without killing any process.

## `portpool clean`

Removes stale leases.

With `--all`, considers all known worktrees.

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

## `portpool changelog`

Print release notes from the published CHANGELOG.

```text
portpool changelog                Print the currently-installed version's section.
portpool changelog <version>      Print a specific version (e.g. v1.0.0 or 1.0.0).
portpool changelog --since <ver>  Print every release strictly newer than <ver>, newest first.
portpool changelog --all          Print the entire CHANGELOG verbatim, including [Unreleased].
```

Source: `raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md`, where `(repo, tag)` come from `~/.local/state/portpool/install.json`, the `PORTPOOL_REPO` env var, or a compiled-in default. Network failures degrade to a one-line note on stderr — the command always exits 0 on success paths.

The same machinery is invoked automatically after `portpool update` (for new sections since the previous installed version) and at the end of `install.sh` (for the just-installed version).

## `portpool update`

Self-updates installations that were created by the official installer (`install.sh`).

With no flags, checks for a newer release and, if one exists, downloads it, verifies its SHA256 checksum, and atomically replaces the running binary via `fs::rename`. Refuses to proceed if the checksum does not match — the error message includes both the expected and actual hashes.

With `--check`, reports whether an update is available without downloading or replacing anything. Exits 0 in both the "up to date" and "update available" cases (v1); machine-readable status via `--json` or a distinct exit code is deferred until a real consumer asks for it.

**Prerequisites for self-update:** the binary must have been installed by `install.sh`, which writes `~/.local/state/portpool/install.json`. When that file is absent, the command prints a "no installer metadata" message and exits 0 without error. When `managed: false` is set in the metadata (e.g., a Homebrew install), the command instructs the user to update through their package manager instead.

**macOS Gatekeeper (v1 caveat):** the downloaded binary is not yet code-signed. After `portpool update`, macOS may quarantine the replacement binary on first run. See the README for the `xattr` workaround. Code signing is planned for v2.

**Windows:** Windows is built in CI but does not ship an installer. Use `cargo install --path .` from a checkout to build locally. `portpool update` is not supported on Windows in v1.

## `portpool uninstall`

Removes Portpool's local state and, when the install is managed by the official installer, the binary itself.

Without `--yes`, lists what will be deleted and asks for confirmation.

What gets removed:

- The state directory at `~/.local/state/portpool` (contains `leases.sqlite` and `install.json`)
- The binary at the path recorded in `install.json` — only if `managed: true` is set there

What is left alone:

- The binary, if `install.json` is missing or marks the install as unmanaged (e.g., a Homebrew install). The command points at the package manager instead.
- `.portpool.env` files inside individual repos. They are gitignored and harmless; remove them manually if you want a clean sweep.

Examples:

```bash
portpool uninstall          # confirm interactively, then remove
portpool uninstall --yes    # remove without prompting
```

On Unix, removing the running binary is safe — the kernel keeps the inode open until the process exits, so `portpool uninstall` finishes cleanly even though the binary file is unlinked mid-execution. Subsequent invocations of `portpool` will then fail with "command not found".
