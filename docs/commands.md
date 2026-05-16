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
- write `.portpool.env`
- ensure `.portpool.env` is ignored by Git
- print assigned services and the Docker Compose project name

This is the command intended to run after creating a worktree and installing dependencies:

```bash
pnpm install
portpool setup
```

## `portpool env`

Prints shell exports for the current worktree.

Example:

```bash
eval "$(portpool env)"
pnpm dev
```

## `portpool run -- <command>`

Runs a command with the current worktree's generated env injected.

Example:

```bash
portpool run -- pnpm dev
```

## `portpool compose <args...>`

Wraps Docker Compose with the correct project name and env file.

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

## `portpool update`

Self-updates installations that were created by the official installer.

For package-manager installs, this command should explain the correct update path instead of replacing the binary directly.
