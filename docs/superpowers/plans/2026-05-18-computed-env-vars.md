# Computed env vars Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an optional top-level `env:` block to `.ports.yml` whose templated values are resolved against allocated ports + COMPOSE_PROJECT_NAME at `portpool setup`, then written into `.portpool.env` and inherited by `portpool run` / `portpool compose` / `portpool env`.

**Architecture:** Purely additive. A new `env: BTreeMap<String, String>` field on `PortConfig` with `#[serde(default)]`, an internal template parser (`Segment` enum + `parse_template`) and `substitute()` helper in `env.rs`, plus validation in `PortConfig::load`. `env_pairs()` calls `substitute` for each entry and appends the resolved pairs. No new files, no new dependencies. Backward compatible: `.ports.yml` without an `env:` block continues to work unchanged.

**Tech Stack:** Rust 2024, `serde` / `serde_yaml`, `anyhow`, existing `BTreeMap`-based config, `assert_cmd` for integration tests.

**Spec:** `docs/superpowers/specs/2026-05-18-computed-env-vars-design.md`

---

## File Structure

| File | Change |
|---|---|
| `src/config.rs` | Add `env` field to `PortConfig`; add `COMPOSE_PROJECT_NAME` const + `template_namespace()` helper; validation loop in `load()`; tests |
| `src/env.rs` | Add `Segment` enum + `parse_template` + `substitute`; extend `env_pairs` to append computed vars; tests |
| `src/app.rs` | Update test fixture's direct `PortConfig { ... }` construction (compile-only fix) |
| `src/commands/init.rs` | Append commented `env:` example to boilerplate |
| `tests/fixtures/computed-env.yml` | NEW: fixture with services + env block |
| `tests/lifecycle.rs` | New end-to-end test |
| `docs/config.md` | New "Computed env" subsection |
| `README.md` | Extend example, mention composite URLs |
| `concept.md` | Short paragraph after "Generated Env" |
| `roadmap.md` | New M6 section |

---

## Task 1: Add `env` field to `PortConfig`

**Files:**
- Modify: `src/config.rs`
- Modify: `src/app.rs:84` (test fixture)
- Modify: `src/env.rs:116` (test fixture)

- [ ] **Step 1: Write the failing test**

Add to the `tests` module at the bottom of `src/config.rs`:

```rust
    #[test]
    fn loads_config_with_empty_env_block() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv: {}\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert!(config.env.is_empty());
    }

    #[test]
    fn loads_config_without_env_block() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert!(config.env.is_empty());
    }

    #[test]
    fn loads_config_with_env_entries_present() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  APP_URL: \"http://localhost:${PORT}\"\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert_eq!(config.env.len(), 1);
        assert_eq!(config.env.get("APP_URL").unwrap(), "http://localhost:${PORT}");
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib config:: 2>&1 | tail -30`
Expected: FAIL — `config.env` does not exist on `PortConfig`.

- [ ] **Step 3: Add the field to `PortConfig`**

Edit `src/config.rs`, replacing the `PortConfig` struct definition:

```rust
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PortConfig {
    pub(crate) services: BTreeMap<String, ServiceConfig>,
    #[serde(default)]
    pub(crate) env: BTreeMap<String, String>,
}
```

- [ ] **Step 4: Update direct struct constructions**

`src/app.rs:84` (inside the `tests` module) currently reads:

```rust
        let config = PortConfig { services: svc_map };
```

Replace with:

```rust
        let config = PortConfig {
            services: svc_map,
            env: BTreeMap::new(),
        };
```

`src/env.rs:116` (inside the `fixture_config` helper) currently reads:

```rust
        PortConfig { services }
```

Replace with:

```rust
        PortConfig {
            services,
            env: BTreeMap::new(),
        }
```

- [ ] **Step 5: Run all tests to verify they pass**

Run: `cargo test --lib 2>&1 | tail -20`
Expected: all tests pass, including the three new ones.

- [ ] **Step 6: Run clippy and fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: no warnings, no formatting changes needed.

- [ ] **Step 7: Commit**

```bash
git add src/config.rs src/app.rs src/env.rs
git commit -m "feat(config): add optional env field to PortConfig

Empty/missing env block preserves current behavior. Serde default
makes the field backward compatible with every existing .ports.yml.
Tests for parse round-trip and the no-env-block legacy path.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 2: Template parser (`Segment` + `parse_template`)

**Files:**
- Modify: `src/env.rs`

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module at the bottom of `src/env.rs`:

```rust
    #[test]
    fn parse_template_literal_only() {
        let segs = parse_template("hello world").unwrap();
        assert_eq!(segs, vec![Segment::Lit("hello world")]);
    }

    #[test]
    fn parse_template_single_ref() {
        let segs = parse_template("${PORT}").unwrap();
        assert_eq!(segs, vec![Segment::Ref("PORT")]);
    }

    #[test]
    fn parse_template_mixed_segments() {
        let segs = parse_template("http://localhost:${PORT}/path").unwrap();
        assert_eq!(
            segs,
            vec![
                Segment::Lit("http://localhost:"),
                Segment::Ref("PORT"),
                Segment::Lit("/path"),
            ]
        );
    }

    #[test]
    fn parse_template_multiple_refs() {
        let segs = parse_template("${A}-${B}").unwrap();
        assert_eq!(
            segs,
            vec![
                Segment::Ref("A"),
                Segment::Lit("-"),
                Segment::Ref("B"),
            ]
        );
    }

    #[test]
    fn parse_template_literal_dollar_passes_through() {
        let segs = parse_template("price is $100").unwrap();
        assert_eq!(segs, vec![Segment::Lit("price is $100")]);
    }

    #[test]
    fn parse_template_unterminated_brace_errors() {
        let err = parse_template("foo ${BAR").unwrap_err().to_string();
        assert!(err.contains("unterminated"), "got: {err}");
    }

    #[test]
    fn parse_template_empty_braces_errors() {
        let err = parse_template("${}").unwrap_err().to_string();
        assert!(err.contains("empty"), "got: {err}");
    }

    #[test]
    fn parse_template_invalid_name_lowercase_errors() {
        let err = parse_template("${port}").unwrap_err().to_string();
        assert!(err.contains("must match"), "got: {err}");
    }

    #[test]
    fn parse_template_invalid_name_leading_digit_errors() {
        let err = parse_template("${1PORT}").unwrap_err().to_string();
        assert!(err.contains("must match"), "got: {err}");
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib env:: 2>&1 | tail -30`
Expected: FAIL — `Segment` and `parse_template` not defined.

- [ ] **Step 3: Implement the parser**

Add to `src/env.rs` after the existing `shell_quote` function (around line 70):

```rust
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Segment<'a> {
    Lit(&'a str),
    Ref(&'a str),
}

pub(crate) fn parse_template(template: &str) -> anyhow::Result<Vec<Segment<'_>>> {
    use anyhow::bail;
    let mut segments = Vec::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut lit_start = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if i > lit_start {
                segments.push(Segment::Lit(&template[lit_start..i]));
            }
            let name_start = i + 2;
            let mut j = name_start;
            while j < bytes.len() && bytes[j] != b'}' {
                j += 1;
            }
            if j >= bytes.len() {
                bail!("unterminated '${{' starting at offset {i}");
            }
            if j == name_start {
                bail!("empty '${{}}' at offset {i}");
            }
            let name = &template[name_start..j];
            if !is_valid_name(name) {
                bail!("'${{}}' name '{name}' must match [A-Z_][A-Z0-9_]*");
            }
            segments.push(Segment::Ref(name));
            i = j + 1;
            lit_start = i;
        } else {
            i += 1;
        }
    }
    if lit_start < bytes.len() {
        segments.push(Segment::Lit(&template[lit_start..]));
    }
    Ok(segments)
}

fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib env::tests::parse_template 2>&1 | tail -20`
Expected: all 9 parse_template tests pass.

- [ ] **Step 5: Run clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/env.rs
git commit -m "feat(env): add internal template parser (Segment + parse_template)

Parses '\${VAR}' references and literal segments. Strict: requires
[A-Z_][A-Z0-9_]* names, rejects unterminated braces and empty braces.
Literal '\$' outside '\${...}' passes through. Shared by validation
in PortConfig::load and runtime substitution.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 3: `substitute()` helper

**Files:**
- Modify: `src/env.rs`

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module at the bottom of `src/env.rs`:

```rust
    fn lookup(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn substitute_resolves_single_ref() {
        let map = lookup(&[("PORT", "34127")]);
        let out = substitute("http://localhost:${PORT}", &map).unwrap();
        assert_eq!(out, "http://localhost:34127");
    }

    #[test]
    fn substitute_resolves_multiple_refs() {
        let map = lookup(&[("A", "1"), ("B", "2")]);
        let out = substitute("${A}-${B}", &map).unwrap();
        assert_eq!(out, "1-2");
    }

    #[test]
    fn substitute_passes_through_no_refs() {
        let map = lookup(&[]);
        let out = substitute("plain text", &map).unwrap();
        assert_eq!(out, "plain text");
    }

    #[test]
    fn substitute_passes_through_literal_dollar() {
        let map = lookup(&[]);
        let out = substitute("$100", &map).unwrap();
        assert_eq!(out, "$100");
    }

    #[test]
    fn substitute_unknown_ref_errors() {
        let map = lookup(&[("KNOWN", "1")]);
        let err = substitute("${UNKNOWN}", &map).unwrap_err().to_string();
        assert!(err.contains("undefined variable"), "got: {err}");
        assert!(err.contains("UNKNOWN"), "got: {err}");
    }

    #[test]
    fn substitute_propagates_parse_error() {
        let map = lookup(&[]);
        let err = substitute("${unterminated", &map).unwrap_err().to_string();
        assert!(err.contains("unterminated"), "got: {err}");
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib env::tests::substitute 2>&1 | tail -20`
Expected: FAIL — `substitute` not defined.

- [ ] **Step 3: Implement `substitute`**

Add to `src/env.rs` immediately after `parse_template`:

```rust
/// Resolves `${VAR}` references in `template` against `map`.
///
/// Defensive: returns `Err` for unknown references even though
/// `PortConfig::load` is expected to catch unknown refs before
/// values reach this function. Callers should treat unknown
/// references in production paths as a missed validation step,
/// not as a recoverable runtime condition.
pub(crate) fn substitute(
    template: &str,
    map: &std::collections::BTreeMap<String, String>,
) -> anyhow::Result<String> {
    use anyhow::bail;
    let segments = parse_template(template)?;
    let mut out = String::with_capacity(template.len());
    for seg in segments {
        match seg {
            Segment::Lit(s) => out.push_str(s),
            Segment::Ref(name) => match map.get(name) {
                Some(v) => out.push_str(v),
                None => bail!("undefined variable '{name}'"),
            },
        }
    }
    Ok(out)
}
```

- [ ] **Step 4: Run tests**

Run: `cargo test --lib env::tests::substitute 2>&1 | tail -20`
Expected: all 6 substitute tests pass.

- [ ] **Step 5: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/env.rs
git commit -m "feat(env): add substitute() helper built on parse_template

Resolves \${VAR} references against a string lookup map. Defensive
against unknown refs (returns Err with the offending name) even
though PortConfig::load is the canonical place that prevents
unknown refs in normal flow.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 4: Validate `env:` block in `PortConfig::load`

**Files:**
- Modify: `src/config.rs`

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module at the bottom of `src/config.rs`:

```rust
    #[test]
    fn rejects_empty_env_key() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  '': \"x\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("cannot be empty"), "got: {err}");
    }

    #[test]
    fn rejects_invalid_env_key_chars() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  bad-key: \"x\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("must match"), "got: {err}");
    }

    #[test]
    fn rejects_env_key_collision_with_port_var() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  PORT: \"x\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("shadows the port-var"), "got: {err}");
        assert!(err.contains("'web'"), "got: {err}");
    }

    #[test]
    fn rejects_env_key_reserved_compose_project_name() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  COMPOSE_PROJECT_NAME: \"x\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("reserved"), "got: {err}");
    }

    #[test]
    fn rejects_undefined_template_reference() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  URL: \"${OTHER}\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("undefined variable"), "got: {err}");
        assert!(err.contains("OTHER"), "got: {err}");
        assert!(err.contains("URL"), "got: {err}");
    }

    #[test]
    fn rejects_unterminated_brace_in_template() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  URL: \"http://${PORT\"\n",
        );
        let err = PortConfig::load(dir.path()).unwrap_err().to_string();
        assert!(err.contains("unterminated"), "got: {err}");
    }

    #[test]
    fn accepts_compose_project_name_reference() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  PROJECT: \"${COMPOSE_PROJECT_NAME}\"\n",
        );
        PortConfig::load(dir.path()).unwrap();
    }

    #[test]
    fn accepts_template_with_known_port_var() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  URL: \"http://localhost:${PORT}\"\n",
        );
        PortConfig::load(dir.path()).unwrap();
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib config:: 2>&1 | tail -40`
Expected: FAIL — validation is not yet in place; some tests will pass (parse succeeds) but the negative-path ones fail because no error is raised.

- [ ] **Step 3: Implement validation**

Edit `src/config.rs`. Add the constant + helper just above `impl PortConfig`:

```rust
pub(crate) const COMPOSE_PROJECT_NAME: &str = "COMPOSE_PROJECT_NAME";

impl PortConfig {
    /// Returns the set of names a template `${VAR}` may legally reference.
    /// Single source of truth for the template namespace, consulted both
    /// by validation in `load()` and by `env_pairs()` at resolution time.
    pub(crate) fn template_namespace(&self) -> std::collections::BTreeSet<&str> {
        let mut names: std::collections::BTreeSet<&str> = self
            .services
            .values()
            .map(|s| s.env.as_str())
            .collect();
        names.insert(COMPOSE_PROJECT_NAME);
        names
    }
}
```

Then extend `PortConfig::load`. The existing per-service validation loop should be followed by a new env-block validation loop. Add this block after the existing services-validation `for` loop, just before `Ok(config)`:

```rust
        // Build name set for the env block: port vars + reserved CPN.
        let port_env_names: std::collections::BTreeMap<&str, &str> = config
            .services
            .iter()
            .map(|(svc, sc)| (sc.env.as_str(), svc.as_str()))
            .collect();
        let namespace = config.template_namespace();

        for (key, template) in &config.env {
            if key.trim().is_empty() {
                bail!("env entry name cannot be empty");
            }
            if !is_valid_env_key(key) {
                bail!("env entry name '{key}' must match [A-Z_][A-Z0-9_]*");
            }
            if key == COMPOSE_PROJECT_NAME {
                bail!("env entry 'COMPOSE_PROJECT_NAME' is reserved");
            }
            if let Some(svc) = port_env_names.get(key.as_str()) {
                bail!("env entry '{key}' shadows the port-var for service '{svc}'");
            }
            let segments = crate::env::parse_template(template)
                .with_context(|| format!("env entry '{key}'"))?;
            for seg in segments {
                if let crate::env::Segment::Ref(name) = seg
                    && !namespace.contains(name)
                {
                    bail!("env entry '{key}' references undefined variable '{name}'");
                }
            }
        }
```

Add the `is_valid_env_key` helper at the bottom of the file (mirroring `validate_service_name` already present):

```rust
fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}
```

Make sure the file imports `Context` from `anyhow` (it may already; if not, add `Context` to the `use anyhow::...` line at the top).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib config:: 2>&1 | tail -30`
Expected: all 8 new tests pass; existing tests still pass.

- [ ] **Step 5: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/config.rs
git commit -m "feat(config): validate env block (names, collisions, template refs)

Adds COMPOSE_PROJECT_NAME const and template_namespace() helper as the
single source of truth for valid \${VAR} names. Validation runs in
PortConfig::load fail-fast: empty/invalid keys, port-var collisions,
reserved CPN, undefined template refs, malformed templates all bail
with a user-actionable message.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 5: Wire computed vars into `env_pairs()`

**Files:**
- Modify: `src/env.rs`

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module at the bottom of `src/env.rs`:

```rust
    fn fixture_config_with_env(
        services: &[(&str, u16, &str)],
        env: &[(&str, &str)],
    ) -> PortConfig {
        let mut svc_map = BTreeMap::new();
        for (name, target, env_name) in services {
            svc_map.insert(
                (*name).to_string(),
                ServiceConfig {
                    target: *target,
                    env: (*env_name).to_string(),
                    protocol: None,
                },
            );
        }
        let env_map: BTreeMap<String, String> = env
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        PortConfig {
            services: svc_map,
            env: env_map,
        }
    }

    #[test]
    fn env_pairs_no_env_block_unchanged() {
        let identity = fixture_identity("main");
        let config = fixture_config_with_env(&[("web", 3000, "PORT")], &[]);
        let leases = vec![fixture_lease("web", 30000, 3000)];
        let pairs = env_pairs(&config, &identity, &leases);
        let names: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["PORT", "COMPOSE_PROJECT_NAME"]);
    }

    #[test]
    fn env_pairs_computed_appended_after_port_and_cpn() {
        let identity = fixture_identity("main");
        let config = fixture_config_with_env(
            &[("web", 3000, "PORT")],
            &[("APP_URL", "http://localhost:${PORT}")],
        );
        let leases = vec![fixture_lease("web", 31000, 3000)];
        let pairs = env_pairs(&config, &identity, &leases);
        // Order: PORT, COMPOSE_PROJECT_NAME, APP_URL
        let names: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["PORT", "COMPOSE_PROJECT_NAME", "APP_URL"]);
        let app_url = pairs.iter().find(|(k, _)| k == "APP_URL").unwrap();
        assert_eq!(app_url.1, "http://localhost:31000");
    }

    #[test]
    fn env_pairs_computed_alphabetical_among_themselves() {
        let identity = fixture_identity("main");
        let config = fixture_config_with_env(
            &[("web", 3000, "PORT"), ("db", 5432, "POSTGRES_PORT")],
            &[
                ("ZED_URL", "z-${PORT}"),
                ("ALPHA_URL", "a-${PORT}"),
                ("MID_URL", "m-${POSTGRES_PORT}"),
            ],
        );
        let leases = vec![
            fixture_lease("web", 31000, 3000),
            fixture_lease("db", 35432, 5432),
        ];
        let pairs = env_pairs(&config, &identity, &leases);
        // Find indices of computed vars
        let pos = |name: &str| pairs.iter().position(|(k, _)| k == name).unwrap();
        assert!(pos("ALPHA_URL") < pos("MID_URL"));
        assert!(pos("MID_URL") < pos("ZED_URL"));
        // All computed come after CPN
        assert!(pos("COMPOSE_PROJECT_NAME") < pos("ALPHA_URL"));
    }

    #[test]
    fn env_pairs_computed_resolves_compose_project_name_ref() {
        let identity = fixture_identity("main");
        let config = fixture_config_with_env(
            &[("web", 3000, "PORT")],
            &[("PROJECT", "${COMPOSE_PROJECT_NAME}")],
        );
        let leases = vec![fixture_lease("web", 30000, 3000)];
        let pairs = env_pairs(&config, &identity, &leases);
        let project = pairs.iter().find(|(k, _)| k == "PROJECT").unwrap();
        assert_eq!(project.1, "test-repo-main-deadbeef");
    }

    #[test]
    fn write_env_file_includes_computed_vars() {
        let dir = tempdir().unwrap();
        let mut identity = fixture_identity("main");
        identity.repo_root = dir.path().to_path_buf();
        let config = fixture_config_with_env(
            &[("web", 3000, "PORT")],
            &[("APP_URL", "http://localhost:${PORT}")],
        );
        let leases = vec![fixture_lease("web", 30000, 3000)];
        write_env_file(&identity, &config, &leases).unwrap();
        let content = std::fs::read_to_string(dir.path().join(ENV_FILE)).unwrap();
        assert!(content.contains("PORT=30000"));
        assert!(content.contains("APP_URL=http://localhost:30000"));
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib env:: 2>&1 | tail -30`
Expected: FAIL — `env_pairs` does not yet emit computed vars; tests asserting `APP_URL` presence fail.

- [ ] **Step 3: Extend `env_pairs`**

Edit `src/env.rs`. Replace the existing `env_pairs` function with this expanded version:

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

    // Computed vars: resolve each template against the pairs accumulated so
    // far. PortConfig::load has already validated names and references, so
    // an unknown ref here would mean validation regressed — surface it via
    // panic rather than silently dropping the entry.
    let lookup: std::collections::BTreeMap<String, String> = pairs.iter().cloned().collect();
    for (key, template) in &config.env {
        let value = substitute(template, &lookup)
            .unwrap_or_else(|e| panic!("BUG: env template '{key}' should have been validated: {e}"));
        pairs.push((key.clone(), value));
    }
    pairs
}
```

(`config.env` is a `BTreeMap`, so iteration order is alphabetical by key — that's exactly what the spec asks for.)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib env:: 2>&1 | tail -30`
Expected: all new env_pairs tests pass; existing env_pairs tests still pass.

- [ ] **Step 5: Run the entire suite**

Run: `cargo test 2>&1 | tail -10`
Expected: all unit + integration tests pass.

- [ ] **Step 6: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 7: Commit**

```bash
git add src/env.rs
git commit -m "feat(env): resolve computed vars in env_pairs

After port vars and COMPOSE_PROJECT_NAME are accumulated, each entry
in config.env is resolved via substitute() against that lookup and
appended. BTreeMap iteration gives alphabetical-by-key order for
free. A resolution failure here is a validation regression and panics
rather than silently dropping the entry.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 6: Integration test — `setup` with `env:` block

**Files:**
- Create: `tests/fixtures/computed-env.yml`
- Modify: `tests/lifecycle.rs`

- [ ] **Step 1: Create the fixture**

Write `tests/fixtures/computed-env.yml`:

```yaml
services:
  web:
    target: 3000
    env: PORT

  postgres:
    target: 5432
    env: POSTGRES_PORT

env:
  APP_URL: "http://localhost:${PORT}"
  DATABASE_URL: "postgresql://localhost:${POSTGRES_PORT}/dev"
  PROJECT: "${COMPOSE_PROJECT_NAME}"
```

- [ ] **Step 2: Write the failing integration test**

Append to `tests/lifecycle.rs`:

```rust
#[test]
fn lifecycle_setup_with_computed_env_writes_resolved_values() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/computed-env.yml"),
    )
    .unwrap();

    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();

    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();

    // Port vars and CPN present (positions not asserted).
    assert!(env_text.contains("PORT="), "missing PORT=:\n{env_text}");
    assert!(
        env_text.contains("POSTGRES_PORT="),
        "missing POSTGRES_PORT=:\n{env_text}"
    );
    assert!(
        env_text.contains("COMPOSE_PROJECT_NAME="),
        "missing CPN=:\n{env_text}"
    );

    // Computed vars present and resolved.
    let lines: Vec<&str> = env_text.lines().collect();
    let app_url_line = lines
        .iter()
        .find(|l| l.starts_with("APP_URL="))
        .expect("APP_URL missing");
    let port_line = lines
        .iter()
        .find(|l| l.starts_with("PORT="))
        .expect("PORT missing");
    let port_value = port_line.trim_start_matches("PORT=");
    assert_eq!(
        *app_url_line,
        format!("APP_URL=http://localhost:{port_value}")
    );

    let db_url_line = lines
        .iter()
        .find(|l| l.starts_with("DATABASE_URL="))
        .expect("DATABASE_URL missing");
    let pg_line = lines
        .iter()
        .find(|l| l.starts_with("POSTGRES_PORT="))
        .expect("POSTGRES_PORT missing");
    let pg_value = pg_line.trim_start_matches("POSTGRES_PORT=");
    assert_eq!(
        *db_url_line,
        format!("DATABASE_URL=postgresql://localhost:{pg_value}/dev")
    );

    let project_line = lines
        .iter()
        .find(|l| l.starts_with("PROJECT="))
        .expect("PROJECT missing");
    let cpn_line = lines
        .iter()
        .find(|l| l.starts_with("COMPOSE_PROJECT_NAME="))
        .expect("CPN missing");
    let cpn_value = cpn_line.trim_start_matches("COMPOSE_PROJECT_NAME=");
    assert_eq!(*project_line, format!("PROJECT={cpn_value}"));

    // Ordering invariant: every computed var comes after CPN.
    let cpn_idx = lines
        .iter()
        .position(|l| l.starts_with("COMPOSE_PROJECT_NAME="))
        .unwrap();
    for name in ["APP_URL=", "DATABASE_URL=", "PROJECT="] {
        let idx = lines.iter().position(|l| l.starts_with(name)).unwrap();
        assert!(
            idx > cpn_idx,
            "{name} should come after COMPOSE_PROJECT_NAME=:\n{env_text}"
        );
    }

    // Computed vars among themselves are alphabetical by key.
    let comp_positions: Vec<usize> = ["APP_URL=", "DATABASE_URL=", "PROJECT="]
        .iter()
        .map(|n| lines.iter().position(|l| l.starts_with(n)).unwrap())
        .collect();
    assert_eq!(
        comp_positions,
        {
            let mut sorted = comp_positions.clone();
            sorted.sort();
            sorted
        },
        "computed vars not in alphabetical order:\n{env_text}"
    );
}
```

- [ ] **Step 3: Run the test**

Run: `cargo test --test lifecycle lifecycle_setup_with_computed_env 2>&1 | tail -30`
Expected: PASS (Task 5 already provides the implementation).

- [ ] **Step 4: Run the whole suite as a sanity check**

Run: `cargo test 2>&1 | tail -10`
Expected: all tests pass.

- [ ] **Step 5: Commit**

```bash
git add tests/fixtures/computed-env.yml tests/lifecycle.rs
git commit -m "test(lifecycle): end-to-end setup with computed env block

Fixture with three computed entries (port-var ref, second port-var
ref, COMPOSE_PROJECT_NAME ref). Asserts substitution correctness,
post-CPN ordering, and alphabetical order among computed vars.
Deliberately does NOT assert a specific port-var ordering — that's
the lease store's contract, not this feature's.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 7: Update `portpool init` template

**Files:**
- Modify: `src/commands/init.rs`

- [ ] **Step 1: Update the template string**

Edit `src/commands/init.rs`, replacing the `sample` literal:

```rust
    let sample = r#"services:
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
"#;
```

- [ ] **Step 2: Run the existing init lifecycle test**

Run: `cargo test --test lifecycle init 2>&1 | tail -20`
Expected: pass — the existing `lifecycle_init_setup_release_clean` and `init_twice_errors_second_time` tests still assert what they always asserted (file exists, second init fails).

- [ ] **Step 3: Run the entire suite**

Run: `cargo test 2>&1 | tail -10`
Expected: all tests pass.

- [ ] **Step 4: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add src/commands/init.rs
git commit -m "feat(init): include commented env: example in default .ports.yml

Surfaces the new computed env vars feature on first 'portpool init'
without breaking the existing minimal-template contract. Uncommenting
yields a working example.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 8: Documentation updates

**Files:**
- Modify: `docs/config.md`
- Modify: `README.md`
- Modify: `concept.md`
- Modify: `roadmap.md`

- [ ] **Step 1: Extend `docs/config.md`**

Append the following subsection between the `.portpool.env` section and the `Docker Compose` section (insert before `## Docker Compose`):

```markdown
## Computed env (`env:` block in `.ports.yml`)

`.ports.yml` may optionally declare a top-level `env:` block. Each entry maps an env-var name to a template string. Templates use `${VAR}` referencing either a port-var name (any value declared under `services[*].env`) or the literal `COMPOSE_PROJECT_NAME`.

```yaml
services:
  postgres:
    target: 5432
    env: POSTGRES_PORT

  web:
    target: 3000
    env: PORT

env:
  DATABASE_URL: "postgresql://app:dev@localhost:${POSTGRES_PORT}/app_dev"
  APP_URL: "http://localhost:${PORT}"
```

At `portpool setup`, templates are resolved against the allocated ports and the resulting `KEY=value` lines are appended to `.portpool.env` after `COMPOSE_PROJECT_NAME`. `portpool run`, `portpool compose`, and `portpool env` inherit the resolved values via the same `.portpool.env`.

Rules:

- Only `${VAR}` syntax is recognized. No `$VAR`, no `${VAR:-default}`, no nested or chained references between computed entries.
- A bare `$` outside `${...}` passes through unchanged.
- Entry names must match `[A-Z_][A-Z0-9_]*`, cannot equal `COMPOSE_PROJECT_NAME`, and cannot shadow any `services[*].env` name.
- Unknown references, malformed `${...}`, and empty `${}` cause `portpool setup` to fail with an actionable error.
```

- [ ] **Step 2: Extend `README.md`**

Find the "Example" section in `README.md`. Replace the `.ports.yml` example with this expanded version:

```yaml
# .ports.yml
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

# Optional: composite env vars derived from allocated ports.
env:
  APP_URL: "http://localhost:${PORT}"
  DATABASE_URL: "postgresql://localhost:${POSTGRES_PORT}/dev"
```

And the "Generated env" example:

```bash
# .portpool.env
# Generated by portpool. Do not edit.
PORT=34127
API_PORT=38142
POSTGRES_PORT=45433
COMPOSE_PROJECT_NAME=shop-feature-cart-a13f9c
APP_URL=http://localhost:34127
DATABASE_URL=postgresql://localhost:45433/dev
```

Add one sentence directly after the generated-env code block:

> Composite env values (e.g. `APP_URL`, `DATABASE_URL`) are templated from `${VAR}` references in the `env:` block of `.ports.yml` and resolved at `portpool setup`. See [docs/config.md](docs/config.md) for the full syntax.

- [ ] **Step 3: Extend `concept.md`**

Find the `## Generated Env` section in `concept.md`. After its closing paragraph (the one ending with "`.portpool.env` is owned by the CLI and should be gitignored."), insert:

```markdown
### Computed env vars

`.ports.yml` may optionally declare a top-level `env:` block whose values are template strings referencing allocated port vars (`${POSTGRES_PORT}`, `${PORT}`, ...) and `${COMPOSE_PROJECT_NAME}`. Portpool resolves these at `setup` time and writes the resulting `KEY=value` lines into `.portpool.env` after the port block. This is how composite URLs (`DATABASE_URL`, `APP_URL`, ...) flow into `portpool run`, `portpool compose`, and `portpool env` without per-consumer shell glue.

Templates are intentionally minimal: `${VAR}` only, no defaults, no chained references, no shell-style interpolation. Unknown references fail at `setup` with a clear error.
```

- [ ] **Step 4: Append M6 to `roadmap.md`**

Append the following milestone after M5 in `roadmap.md`:

```markdown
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
```

- [ ] **Step 5: Verify the changes render correctly**

Run: `cargo build` (no test impact expected from doc-only changes, but ensures nothing broke).

- [ ] **Step 6: Commit**

```bash
git add docs/config.md README.md concept.md roadmap.md
git commit -m "docs(m6): document computed env vars

- docs/config.md gains a Computed env subsection with syntax + rules
- README.md example extended with an env: block and resolved output
- concept.md describes computed vars as the explicit motivation for
  composite URLs flowing through portpool
- roadmap.md gets an M6 entry, marked shipped 2026-05-18

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Self-review checklist (run after all 8 tasks complete)

- [ ] `cargo test` — all unit + integration tests pass
- [ ] `cargo clippy --all-targets -- -D warnings` — no warnings
- [ ] `cargo fmt --check` — no formatting drift
- [ ] `cargo build --release` — release build still compiles
- [ ] Spec coverage: every section of the spec maps to at least one task above (verified during plan authoring)
