---
name: portpool-repo-prep
description: Use when preparing a Git repository or worktree to use Portpool for stable local development ports, generated .portpool.env files, and Docker Compose project isolation. Use when adding or reviewing .ports.yml, updating Compose port mappings, wiring dev commands to allocated port environment variables, or verifying portpool setup/status.
---

# Portpool Repo Prep

## Goal

Prepare a repo so Portpool owns machine-local host port assignments while the repo only commits service intent.

The committed repo should contain:

- `.ports.yml` with service names, internal target ports, env var names, and optional protocol.
- App or Compose config that reads those env vars for host ports.
- `.gitignore` entry for `.portpool.env`.

The repo should not contain:

- Hardcoded allocated host ports from `.portpool.env`.
- A committed `.portpool.env`.
- Shared lease database state from `~/.local/state/portpool`.

## First Checks

1. Confirm the repo is a Git worktree.
2. Read existing dev docs and startup config before editing: `README*`, `docker-compose*.yml`, package scripts, Makefiles, Procfiles, `.env.example`, and framework config.
3. Identify every locally exposed service and its internal/default port. Common examples are web apps, APIs, databases, queues, mail catchers, object storage, and admin UIs.
4. Preserve existing internal target ports unless the app itself is changing. Portpool allocates host ports; it should not require changing container or process target ports.

## Add `.ports.yml`

Create `.ports.yml` only if it does not already exist. If it exists, merge carefully and preserve intentional service names.

Use this shape:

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

Rules:

- Service names should be stable, lowercase, and match the app vocabulary.
- `target` is the port used inside the process or container.
- `env` is the variable that receives the allocated host port.
- `protocol` is optional and defaults to `tcp`.
- Prefer one service entry per externally exposed host port.

## Wire Runtime Config

For host processes, make the dev command read the configured env variable:

```bash
portpool run -- npm run dev
```

or:

```bash
eval "$(portpool env)"
npm run dev
```

For Docker Compose, use env interpolation for host ports:

```yaml
services:
  web:
    ports:
      - "${PORT}:3000"

  postgres:
    ports:
      - "${POSTGRES_PORT}:5432"
```

Do not replace the container-side target port with the allocated env var. The env var belongs on the host side of a Compose mapping.

Prefer `portpool compose <args...>` over raw `docker compose` in docs and scripts that need isolation. It supplies:

```bash
docker compose --project-name <worktree-project> --env-file .portpool.env <args...>
```

## Git Ignore

Ensure `.portpool.env` is ignored:

```gitignore
.portpool.env
```

Do not commit generated values from `.portpool.env`. If examples are useful, document the variable names in `.env.example` without real allocated host ports.

## Verification

Run the smallest useful verification for the repo:

```bash
portpool setup
portpool status
```

If developing Portpool itself from this repo, use:

```bash
cargo run -- setup
cargo run -- status
```

Also check:

- `.portpool.env` was generated and remains untracked.
- `.ports.yml` service names match the documented workflows.
- Compose host port mappings use `${ENV}:target`.
- Dev commands are documented with `portpool run -- ...`, `eval "$(portpool env)"`, or `portpool compose ...`.

## Safety Rules

- Do not manually edit `.portpool.env`; regenerate it with `portpool setup`.
- Do not run `portpool kill`, `portpool release`, or `portpool clean --all` unless the user asked for teardown or cleanup.
- Do not overwrite an existing `.ports.yml` without inspecting it and preserving user intent.
- Do not commit local lease state from `~/.local/state/portpool/leases.sqlite`.
- Do not add a background daemon, proxy, or Docker API integration when the task is only repo prep.

## Current Portpool Caveats

This repo's v1 implementation stores leases in:

```text
~/.local/state/portpool/leases.sqlite
```

Process inspection is host TCP-focused and uses `lsof`. UDP entries can be configured, but process ownership/status behavior is limited.

`portpool update` is a placeholder until release installer metadata and endpoints exist.
