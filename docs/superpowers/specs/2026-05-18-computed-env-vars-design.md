---
status: Approved
autonomy: hands-off
milestone: M6
---

# Computed env vars in `.ports.yml`

## Motivation

A real-world portpool consumer (inflight-mono) wraps `portpool` in a `dev.sh` script. The script's `load_portpool()` function reads `.portpool.env`, then constructs six composite URLs from the allocated ports:

```bash
export DATABASE_URL="postgresql://inflight:inflight_dev@localhost:${POSTGRES_PORT}/inflight_dev"
export S3_ENDPOINT="http://localhost:${MINIO_API_PORT}"
export NEXT_PUBLIC_S3_URL="http://localhost:${MINIO_API_PORT}/inflight-media"
export RENDERER_URL="http://localhost:${RENDERER_PORT}"
export BETTER_AUTH_URL="http://localhost:${PORT}"
export NEXT_PUBLIC_APP_URL="http://localhost:${PORT}"
```

This block is per-repo boilerplate that every consumer rebuilds. It also means the `web` and `worker` cases of `dev.sh` cannot use `portpool run -- pnpm dev` directly — they have to call `load_portpool` first to set up the composite URLs.

Moving template substitution into portpool collapses this boilerplate. After the change, `dev.sh::load_portpool()` shrinks from ~15 lines to one or two, and `web` / `worker` subcommands become straight `portpool run -- pnpm dev` / `portpool run -- pnpm worker`.

## Scope

Add an optional top-level `env:` field to `.ports.yml`. Each entry is a literal env-var name mapped to a template string. Templates use `${VAR}` syntax referencing port-var names (`services[*].env`) and the literal `COMPOSE_PROJECT_NAME`. At `portpool setup`, portpool resolves templates against the allocated ports and writes the resulting `KEY=value` pairs into `.portpool.env` alongside port vars. `portpool run`, `portpool compose`, and `portpool env` inherit the new pairs through the existing `env_pairs()` path with no per-command change.

## Out of scope

- Chained references between computed vars (computed vars cannot reference each other; only port vars + `COMPOSE_PROJECT_NAME`).
- `${VAR:-default}` fallback syntax.
- Bareword `$VAR` references.
- Reading from process env / shell vars.
- Multiline values, heredocs, JSON-quoted values.
- Per-environment overlays (dev/staging/prod variants).

## Schema

`.ports.yml` gains one optional top-level field:

```yaml
services:
  postgres: { target: 5432, env: POSTGRES_PORT }
  minio_api: { target: 9000, env: MINIO_API_PORT }
  web: { target: 3000, env: PORT }

env:
  DATABASE_URL: "postgresql://inflight:inflight_dev@localhost:${POSTGRES_PORT}/inflight_dev"
  S3_ENDPOINT: "http://localhost:${MINIO_API_PORT}"
  NEXT_PUBLIC_APP_URL: "http://localhost:${PORT}"
```

Omitting `env:` (or providing an empty map) keeps existing `.ports.yml` files behaving identically. This is purely additive.

## Template syntax

Exactly one form is recognized: `${VAR}` where `VAR` is one of:

- any value of `services[*].env` (e.g. `POSTGRES_PORT`)
- the literal token `COMPOSE_PROJECT_NAME`

There is **no** support for:

- bareword `$VAR`
- `${VAR:-default}` fallbacks
- nested `${${X}}`
- backslash escaping
- references to other entries in the `env:` block (no chained substitution)

Literal `$` outside a `${...}` is passed through unchanged. A `${...}` form that does not match the above grammar (unterminated brace, empty `${}`, lowercase var name, characters outside `[A-Z_][A-Z0-9_]*`) is a validation error at setup time.

## Resolution timing

Resolution runs inside `env::env_pairs()` after the port-var map is built and `COMPOSE_PROJECT_NAME` is added. The order of operations is:

1. Collect `(env_var_name, host_port_string)` pairs from leases (existing behavior, alphabetical by service name).
2. Append `("COMPOSE_PROJECT_NAME", identity.compose_project_name)` (existing).
3. Build a lookup map from steps 1+2.
4. For each entry in `config.env` (alphabetical by key for determinism), substitute `${VAR}` against the lookup map; append `(env_name, resolved)` to the output vec.

`write_env_file()` consumes the output vec unchanged.

## Validation rules

All validation runs in `PortConfig::load`. Each failure **bails on first error** (fail-fast), matching the existing pattern in `load()` for `services` validation. A file with three bad templates reports the first; this is consistent with `anyhow!` propagation elsewhere in the project.

Each failure bails with an `anyhow!`-style message matching existing config errors:

| Condition | Error message |
|---|---|
| `env:` key is empty | `env entry name cannot be empty` |
| `env:` key fails `^[A-Z_][A-Z0-9_]*$` | `env entry name '<x>' must match [A-Z_][A-Z0-9_]*` |
| `env:` key duplicates a port-var env | `env entry '<x>' shadows the port-var for service '<svc>'` |
| `env:` key equals `COMPOSE_PROJECT_NAME` | `env entry 'COMPOSE_PROJECT_NAME' is reserved` |
| Template references `${UNKNOWN}` | `env entry '<x>' references undefined variable '<unknown>'` |
| Template has unterminated `${` | `env entry '<x>' has unterminated '${' starting at offset <n>` |
| Template has empty `${}` | `env entry '<x>' has empty '${}' at offset <n>` |

Cross-reference validation (the "undefined variable" check) requires both `config.services` and the literal `COMPOSE_PROJECT_NAME`. To keep `PortConfig::load` self-contained, the substitution-name check uses only `services[*].env` plus the hardcoded `COMPOSE_PROJECT_NAME` — it does NOT need an `Identity` value (we are only checking the *name space*, not resolving values).

### Template namespace (single source of truth)

The set of valid `${VAR}` names is:

```text
{ services[*].env } ∪ { "COMPOSE_PROJECT_NAME" }
```

Both `PortConfig::load` (validation) and `env_pairs()` (resolution) consult the **same** definition. The implementation centralizes this as a private helper in `config.rs` (e.g., `fn template_namespace(&self) -> BTreeSet<&str>`) so the two sites cannot drift. The literal `"COMPOSE_PROJECT_NAME"` constant lives next to that helper.

### `substitute()` contract

`substitute(template, &map) -> Result<String>` is defensive: it returns `Err` for an unknown reference even though `PortConfig::load` is supposed to have caught all unknown refs before the value ever reaches it. The function's doc-comment states this explicitly so future callers cannot assume validated input. The map's key type is `&str` (borrowed); the function signature uses `&BTreeMap<String, String>` to match what `env_pairs()` already builds.

## Generated `.portpool.env` order

```
# Generated by portpool. Do not edit.
MINIO_API_PORT=...       # port vars, in lease-iteration order (unchanged)
POSTGRES_PORT=...
PORT=...
COMPOSE_PROJECT_NAME=... # unchanged
DATABASE_URL=...         # computed vars, alphabetical by env name (NEW)
NEXT_PUBLIC_APP_URL=...
S3_ENDPOINT=...
```

Port-var ordering follows the existing lease-iteration in `env_pairs()` (today: by service name as returned from the lease store). **M6 does not change port-var ordering.** Tests assert that computed vars appear *after* all port vars and `COMPOSE_PROJECT_NAME`, and that computed vars among themselves are sorted alphabetically by env name. They do NOT assert a specific port-var ordering, which is the lease store's contract.

The header comment stays as-is. The file is overwritten on each `portpool setup`.

## Consumer impact

All existing consumers of `env_pairs()` inherit computed vars automatically:

| Caller | Effect |
|---|---|
| `env::write_env_file()` | Computed pairs appended to `.portpool.env` |
| `commands::run::cmd_run` | `portpool run -- <cmd>` injects computed vars into child env |
| `commands::compose::cmd_compose` | `portpool compose <args>` exposes them via `--env-file` |
| `commands::env::cmd_env` | `portpool env` prints them as shell exports |

No per-command code changes required.

## `portpool init` template

The boilerplate written by `init` is extended with a commented-out `env:` example so the feature is discoverable on first use. The uncommented portion stays minimal and identical in shape to today.

```yaml
services:
  web:
    target: 3000
    env: PORT

  api:
    target: 8080
    env: API_PORT

# Optional: composite env vars derived from allocated ports.
# Templates use ${VAR} where VAR is any env-var name declared in services:
# above (e.g. PORT, API_PORT) or the literal COMPOSE_PROJECT_NAME.
# env:
#   APP_URL: "http://localhost:${PORT}"
```

## File structure

| File | Change |
|---|---|
| `src/config.rs` | Add `env: Option<BTreeMap<String,String>>` to `PortConfig`; new validation cases; new tests |
| `src/env.rs` | Add `substitute(template, &map) -> Result<String>`; extend `env_pairs` to resolve and append computed vars; new tests |
| `src/commands/init.rs` | Append commented `env:` block to template |
| `docs/config.md` | New "Computed env" subsection after `.portpool.env` |
| `README.md` | Extend `.ports.yml` example with an `env:` entry; mention composite URLs |
| `concept.md` | Short "Computed env" subsection after "Generated Env" |
| `roadmap.md` | New M6 milestone, marked shipped on completion |

No new files, no new modules, no new external dependencies.

## Test plan

### `src/config.rs` unit tests

- `loads_config_with_env_block` — valid `env:` parses and round-trips
- `backward_compat_no_env_block` — existing happy path still works
- `rejects_empty_env_key`
- `rejects_invalid_env_key_chars` (lowercase, dash, leading digit)
- `rejects_env_key_collision_with_port_var`
- `rejects_env_key_reserved_compose_project_name`
- `rejects_undefined_template_reference`
- `rejects_unterminated_brace`
- `rejects_empty_braces`

### `src/env.rs` unit tests

- `substitute_resolves_single_ref`
- `substitute_resolves_multiple_refs`
- `substitute_passes_through_text_without_refs`
- `substitute_passes_through_literal_dollar` (e.g. `"$100"` stays `"$100"`)
- `env_pairs_appends_computed_vars_after_port_vars_and_cpn`
- `env_pairs_orders_computed_vars_alphabetically`
- `env_pairs_no_env_block_unchanged` (regression guard)
- `write_env_file_includes_computed_vars`

### Integration test (`tests/`)

- End-to-end: tempdir + ephemeral SQLite + `.ports.yml` with an `env:` block → run `setup` → assert `.portpool.env` contains:
  - all expected port vars (positions not asserted; just presence + values)
  - `COMPOSE_PROJECT_NAME` after the port-var block
  - the computed env entries, alphabetically sorted by name, **after** `COMPOSE_PROJECT_NAME`, with `${VAR}` resolved to the allocated port values

## Documentation

After implementation:

- `docs/config.md` gains a "Computed env" subsection demonstrating the inflight-mono use case.
- `README.md`'s example expands by one `env:` entry; the surrounding text gains a sentence explaining "any consumer of `portpool run` / `portpool compose` / `portpool env` sees the resolved values".
- `concept.md` adds a short paragraph after "Generated Env" pointing at composite-URL composition as the explicit motivation.
- `roadmap.md` gets an M6 section, marked shipped.

## Rollout

Single milestone, single PR, additive. Existing `.ports.yml` files remain valid with zero edits. No deprecation, no migration, no flag.

## Validator Findings (deferred)

| Severity | Lens | Location | Recommendation | Why deferred |
|---|---|---|---|---|
| P2-structural | SoC | `src/config.rs:112` (`is_valid_env_key`) + `src/env.rs` (`is_valid_name`) | Consolidate the two byte-for-byte identical predicates into one shared `pub(crate)` helper (likely promote `is_valid_name` and call it from `config.rs`). | Introduces shared API surface across the config/env module boundary. Logic is in sync today; a future character-set change would only need to be applied twice. Defer to a small follow-up. |
