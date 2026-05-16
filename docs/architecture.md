# Architecture

Portpool should stay small in v1. The important part is keeping the domain concepts separate.

## Concepts

## Repo Identity

Identifies the Git repository and worktree from the current directory.

Used to derive:

- `repo_id`
- `worktree_id`
- worktree display name
- Docker Compose project name

## Service Config

Loaded from `.ports.yml`.

Defines which services need host ports and which environment variables should receive them.

## Lease Store

Durable local state stored in SQLite:

```text
~/.local/state/portpool/leases.sqlite
```

The lease store is responsible for stable assignments and conflict avoidance.

## Env Writer

Writes `.portpool.env` from the current worktree's leases.

This module should not allocate ports; it only renders known state.

## Process Inspector

Finds host processes listening on assigned ports.

This should remain isolated because the implementation is platform-specific.

## Compose Runner

Wraps `docker compose` with:

- `--project-name`
- `--env-file .portpool.env`

For v1 this should shell out to Docker instead of using the Docker API directly.

## Command Layer

Owns user interaction, command parsing, confirmations, and printed output.

It should orchestrate the lower-level concepts without owning their state rules.

## Out Of Scope For V1

- background daemon
- automatic proxying
- rewriting arbitrary app config
- direct Docker API management
- remote/team-shared port coordination
- full TUI monitor
