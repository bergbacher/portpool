# Update + installer changelog UX — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a new `src/changelog.rs` module (HTTP fetch + Keep-A-Changelog parser + selectors + renderer), a `portpool changelog` subcommand, post-update inline display via `portpool update`, and an installer-tail call from `install.sh`. Fetch failures are silently non-fatal.

**Architecture:** Pure-logic parser/selector/renderer in `src/changelog.rs`. Networking isolated in `fetch_changelog`. Thin orchestrator `fetch_and_show_since` returns a rendered String. CLI dispatch in `src/commands/changelog.rs` resolves `(repo, tag)` from `install.json` or env-var fallback. Both `update.rs` and `install.sh` consume the same machinery.

**Tech Stack:** Rust 2024, existing `ureq` for HTTP, `anyhow` for errors, hand-rolled Keep-A-Changelog parser. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-05-18-update-changelog-ux-design.md`

---

## File Structure

| File | Change |
|---|---|
| `src/changelog.rs` | NEW: `Section`, `parse_sections`, `select_version`, `select_since`, `render`, `compare`, `fetch_changelog`, `fetch_and_show_since`, tests |
| `src/commands/changelog.rs` | NEW: `cmd_changelog` dispatcher |
| `src/commands/mod.rs` | Register `pub(crate) mod changelog` |
| `src/cli.rs` | Add `Changelog { version: Option<String>, since: Option<String>, all: bool }` variant |
| `src/main.rs` | Register `mod changelog`; dispatch `Commands::Changelog { ... }` |
| `src/update.rs` | After successful rename + metadata write, call `crate::changelog::fetch_and_show_since` |
| `install.sh` | Append `"$bindir/portpool" changelog 2>/dev/null \|\| true` |
| `tests/lifecycle.rs` | Add `changelog_without_install_metadata_and_no_env_bails` |
| `docs/commands.md` | New `portpool changelog` entry |
| `roadmap.md` | New M7 section |

---

## Task 1: Module scaffold + `Section` + `parse_sections`

**Files:**
- Create: `src/changelog.rs`
- Modify: `src/main.rs` (register module)

- [ ] **Step 1: Register the module in `src/main.rs`**

Add `mod changelog;` to the `mod` declarations near the top of `src/main.rs`, alphabetically between `cli` and `commands`:

```rust
mod app;
mod changelog;
mod cli;
mod commands;
mod compose;
mod config;
mod env;
mod identity;
mod lease;
mod process;
mod update;
```

- [ ] **Step 2: Create `src/changelog.rs` with the failing tests**

```rust
// Internal Keep-A-Changelog parser + fetcher + selectors + renderer.
//
// `parse_sections` is pure. `fetch_changelog` is the only function that touches the
// network. `fetch_and_show_since` is a thin orchestrator used by `portpool update`.

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Section {
    /// Version string without surrounding brackets and without leading "v"
    /// (e.g. "1.0.0"). The literal "Unreleased" is preserved as-is.
    pub(crate) version: String,
    /// Date portion of the heading, if present (e.g. "2026-05-17").
    pub(crate) date: Option<String>,
    /// Markdown body between this heading and the next, with leading and
    /// trailing blank lines trimmed.
    pub(crate) body: String,
}

pub(crate) fn parse_sections(content: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Option<(String, Option<String>, Vec<&str>)> = None;
    for line in content.lines() {
        if let Some((ver, date)) = parse_heading(line) {
            if let Some((v, d, body_lines)) = current.take() {
                sections.push(finish(v, d, body_lines));
            }
            current = Some((ver, date, Vec::new()));
        } else if let Some((_, _, ref mut body_lines)) = current {
            body_lines.push(line);
        }
    }
    if let Some((v, d, body_lines)) = current {
        sections.push(finish(v, d, body_lines));
    }
    sections
}

fn finish(version: String, date: Option<String>, body_lines: Vec<&str>) -> Section {
    let joined = body_lines.join("\n");
    Section {
        version,
        date,
        body: joined.trim_matches('\n').to_string(),
    }
}

/// Returns `Some((version_without_brackets_or_v, optional_date))` if `line` is a
/// Keep-A-Changelog version heading; otherwise `None`. Accepts em-dash, en-dash,
/// or hyphen as the separator before the date. Footer link refs like
/// `[1.0.0]: https://...` are not headings and return `None`.
fn parse_heading(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.strip_prefix("## [")?;
    let close = rest.find(']')?;
    let version_raw = &rest[..close];
    let after = rest[close + 1..].trim();
    let date = if after.is_empty() {
        None
    } else {
        let trimmed = after
            .trim_start_matches('—')
            .trim_start_matches('–')
            .trim_start_matches('-')
            .trim();
        if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
    };
    let version = strip_v_prefix(version_raw).to_string();
    Some((version, date))
}

fn strip_v_prefix(s: &str) -> &str {
    s.strip_prefix('v').unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sections_extracts_heading_and_body() {
        let content = "## [1.0.0] — 2026-05-17\n\n### Added\n- Thing\n";
        let sections = parse_sections(content);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].version, "1.0.0");
        assert_eq!(sections[0].date.as_deref(), Some("2026-05-17"));
        assert_eq!(sections[0].body, "### Added\n- Thing");
    }

    #[test]
    fn parse_sections_handles_multiple_versions() {
        let content = "\
## [1.1.0] — 2026-06-01

### Added
- Newer

## [1.0.0] — 2026-05-17

### Added
- Older
";
        let sections = parse_sections(content);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].version, "1.1.0");
        assert!(sections[0].body.contains("- Newer"));
        assert!(!sections[0].body.contains("- Older"));
        assert_eq!(sections[1].version, "1.0.0");
        assert!(sections[1].body.contains("- Older"));
    }

    #[test]
    fn parse_sections_handles_unreleased() {
        let content = "## [Unreleased]\n\nNothing yet.\n\n## [1.0.0] — 2026-05-17\n\nFirst.\n";
        let sections = parse_sections(content);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].version, "Unreleased");
        assert_eq!(sections[0].date, None);
        assert_eq!(sections[1].version, "1.0.0");
    }

    #[test]
    fn parse_sections_accepts_em_dash() {
        let s = parse_sections("## [1.0.0] — 2026-05-17\n");
        assert_eq!(s[0].date.as_deref(), Some("2026-05-17"));
    }

    #[test]
    fn parse_sections_accepts_en_dash() {
        let s = parse_sections("## [1.0.0] – 2026-05-17\n");
        assert_eq!(s[0].date.as_deref(), Some("2026-05-17"));
    }

    #[test]
    fn parse_sections_accepts_hyphen() {
        let s = parse_sections("## [1.0.0] - 2026-05-17\n");
        assert_eq!(s[0].date.as_deref(), Some("2026-05-17"));
    }

    #[test]
    fn parse_sections_handles_no_date() {
        let s = parse_sections("## [1.0.0]\n\nbody\n");
        assert_eq!(s[0].version, "1.0.0");
        assert_eq!(s[0].date, None);
        assert_eq!(s[0].body, "body");
    }

    #[test]
    fn parse_sections_ignores_footer_link_refs() {
        let content = "\
## [1.0.0] — 2026-05-17

body

[1.0.0]: https://github.com/example/repo/releases/tag/v1.0.0
[Unreleased]: https://github.com/example/repo/compare/v1.0.0...HEAD
";
        let sections = parse_sections(content);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].version, "1.0.0");
        assert!(sections[0].body.contains("[1.0.0]:"));
    }

    #[test]
    fn parse_sections_trims_blank_lines_from_body() {
        let content = "## [1.0.0]\n\n\nbody\n\n\n";
        let s = parse_sections(content);
        assert_eq!(s[0].body, "body");
    }

    #[test]
    fn parse_sections_strips_v_prefix_in_heading() {
        // While our own CHANGELOG uses bare numbers, accept `v1.0.0`-style headings.
        let s = parse_sections("## [v1.0.0] — 2026-05-17\n");
        assert_eq!(s[0].version, "1.0.0");
    }

    #[test]
    fn parse_sections_returns_empty_for_no_headings() {
        let s = parse_sections("# Changelog\n\nNothing here.\n");
        assert_eq!(s.len(), 0);
    }
}
```

- [ ] **Step 3: Run tests to verify they pass**

Run: `cargo test --lib changelog::tests::parse_sections 2>&1 | tail -20`
Expected: all 10 parse_sections tests pass.

- [ ] **Step 4: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean. (`Section` and `parse_sections` are only used in tests so far — add `#[allow(dead_code)]` to `Section` and to `parse_sections` if clippy complains; remove in Task 2.)

- [ ] **Step 5: Commit**

```bash
git add src/main.rs src/changelog.rs
git commit -m "feat(changelog): add module + parse_sections (Keep-A-Changelog)

New private module src/changelog.rs hosts the parser, selectors,
renderer, and HTTP fetcher for release notes. parse_sections walks
Keep-A-Changelog headings (## [version] — date) and returns
Section structs with version + optional date + trimmed body. Em-dash,
en-dash, hyphen all accepted as the date separator. Footer link
refs are ignored. v-prefix in headings is normalized away.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 2: Version `compare` + `select_version` + `select_since`

**Files:**
- Modify: `src/changelog.rs`

- [ ] **Step 1: Write the failing tests**

Append to `src/changelog.rs` tests module:

```rust
    #[test]
    fn compare_orders_by_semver_components() {
        assert!(compare("1.0.0", "0.9.9") == std::cmp::Ordering::Greater);
        assert!(compare("1.0.0", "1.0.0") == std::cmp::Ordering::Equal);
        assert!(compare("1.0.0", "1.0.1") == std::cmp::Ordering::Less);
    }

    #[test]
    fn compare_handles_v_prefix() {
        assert!(compare("v1.0.0", "1.0.0") == std::cmp::Ordering::Equal);
        assert!(compare("v1.0.0", "v0.9.0") == std::cmp::Ordering::Greater);
    }

    #[test]
    fn compare_handles_zero_padded_lengths() {
        assert!(compare("1.0", "1.0.0") == std::cmp::Ordering::Equal);
        assert!(compare("1", "1.0.0") == std::cmp::Ordering::Equal);
        assert!(compare("2", "1.99.99") == std::cmp::Ordering::Greater);
    }

    fn fixture_sections() -> Vec<Section> {
        vec![
            Section { version: "Unreleased".into(), date: None, body: "ahead".into() },
            Section { version: "1.2.0".into(), date: Some("2026-07-01".into()), body: "v1.2".into() },
            Section { version: "1.1.0".into(), date: Some("2026-06-01".into()), body: "v1.1".into() },
            Section { version: "1.0.0".into(), date: Some("2026-05-17".into()), body: "v1.0".into() },
        ]
    }

    #[test]
    fn select_version_matches_without_v_prefix() {
        let s = fixture_sections();
        let got = select_version(&s, "1.1.0").unwrap();
        assert_eq!(got.version, "1.1.0");
    }

    #[test]
    fn select_version_matches_with_v_prefix() {
        let s = fixture_sections();
        let got = select_version(&s, "v1.1.0").unwrap();
        assert_eq!(got.version, "1.1.0");
    }

    #[test]
    fn select_version_returns_none_for_unknown() {
        let s = fixture_sections();
        assert!(select_version(&s, "9.9.9").is_none());
    }

    #[test]
    fn select_version_skips_unreleased() {
        let s = fixture_sections();
        assert!(select_version(&s, "Unreleased").is_none());
    }

    #[test]
    fn select_since_returns_strictly_newer_descending() {
        let s = fixture_sections();
        let got = select_since(&s, "1.0.0");
        let versions: Vec<&str> = got.iter().map(|s| s.version.as_str()).collect();
        assert_eq!(versions, vec!["1.2.0", "1.1.0"]);
    }

    #[test]
    fn select_since_excludes_the_baseline_version() {
        let s = fixture_sections();
        let got = select_since(&s, "1.2.0");
        assert!(got.is_empty(), "expected empty, got: {:?}", got);
    }

    #[test]
    fn select_since_normalizes_v_prefix() {
        let s = fixture_sections();
        let got = select_since(&s, "v1.0.0");
        let versions: Vec<&str> = got.iter().map(|s| s.version.as_str()).collect();
        assert_eq!(versions, vec!["1.2.0", "1.1.0"]);
    }

    #[test]
    fn select_since_filters_out_unreleased() {
        let s = fixture_sections();
        // Even when there's nothing released since baseline, Unreleased never appears.
        let got = select_since(&s, "1.2.0");
        assert!(!got.iter().any(|s| s.version == "Unreleased"));
        // And in the normal case it's not in the result either.
        let got2 = select_since(&s, "1.0.0");
        assert!(!got2.iter().any(|s| s.version == "Unreleased"));
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib changelog:: 2>&1 | tail -20`
Expected: FAIL — `compare`, `select_version`, `select_since` not defined.

- [ ] **Step 3: Implement the helpers**

Append to the production code in `src/changelog.rs`, after `strip_v_prefix`:

```rust
use std::cmp::Ordering;

pub(crate) fn select_version<'a>(sections: &'a [Section], version: &str) -> Option<&'a Section> {
    let target = strip_v_prefix(version);
    if target == "Unreleased" {
        return None;
    }
    sections
        .iter()
        .find(|s| s.version != "Unreleased" && s.version == target)
}

pub(crate) fn select_since<'a>(sections: &'a [Section], since: &str) -> Vec<&'a Section> {
    sections
        .iter()
        .filter(|s| s.version != "Unreleased")
        .filter(|s| compare(&s.version, since) == Ordering::Greater)
        .collect()
}

pub(crate) fn compare(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u32> {
        strip_v_prefix(s)
            .split('.')
            .map(|c| c.parse::<u32>().unwrap_or(0))
            .collect()
    };
    let mut av = parse(a);
    let mut bv = parse(b);
    let len = av.len().max(bv.len());
    av.resize(len, 0);
    bv.resize(len, 0);
    av.cmp(&bv)
}
```

If Task 1 added `#[allow(dead_code)]` attributes, remove them now — these new functions consume `Section` and `parse_sections`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib changelog:: 2>&1 | tail -25`
Expected: all 21 tests pass (10 parse + 11 new).

- [ ] **Step 5: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/changelog.rs
git commit -m "feat(changelog): add compare + select_version + select_since

SemVer-component lexicographic comparison with v-prefix normalization
and zero-padding for unequal lengths. Selectors filter out the
[Unreleased] section so it never reaches the inline update display or
the targeted single-version lookup.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 3: `render()`

**Files:**
- Modify: `src/changelog.rs`

- [ ] **Step 1: Write the failing tests**

Append to the tests module in `src/changelog.rs`:

```rust
    #[test]
    fn render_includes_optional_header() {
        let s = fixture_sections();
        let selected: Vec<&Section> = vec![&s[1], &s[2]];
        let out = render(&selected, Some("What's new since 1.0.0:"));
        assert!(out.starts_with("\nWhat's new since 1.0.0:\n\n"));
        assert!(out.contains("## [1.2.0] — 2026-07-01"));
        assert!(out.contains("## [1.1.0] — 2026-06-01"));
    }

    #[test]
    fn render_omits_header_when_none() {
        let s = fixture_sections();
        let selected: Vec<&Section> = vec![&s[1]];
        let out = render(&selected, None);
        assert!(!out.contains("What's new"));
        assert!(out.contains("## [1.2.0] — 2026-07-01"));
    }

    #[test]
    fn render_empty_sections_returns_empty_string() {
        let out = render(&[], Some("header"));
        assert_eq!(out, "");
    }

    #[test]
    fn render_preserves_section_body_verbatim() {
        let s = Section {
            version: "1.0.0".into(),
            date: Some("2026-05-17".into()),
            body: "### Added\n- One\n- Two".into(),
        };
        let out = render(&[&s], None);
        assert!(out.contains("### Added\n- One\n- Two"));
    }

    #[test]
    fn render_section_without_date() {
        let s = Section {
            version: "Unreleased".into(),
            date: None,
            body: "ahead".into(),
        };
        let out = render(&[&s], None);
        assert!(out.contains("## [Unreleased]"));
        assert!(!out.contains("—"));
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib changelog::tests::render 2>&1 | tail -15`
Expected: FAIL — `render` not defined.

- [ ] **Step 3: Implement `render`**

Append to the production code in `src/changelog.rs`:

```rust
pub(crate) fn render(sections: &[&Section], header: Option<&str>) -> String {
    if sections.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    if let Some(h) = header {
        out.push('\n');
        out.push_str(h);
        out.push_str("\n\n");
    }
    for (i, s) in sections.iter().enumerate() {
        out.push_str("## [");
        out.push_str(&s.version);
        out.push(']');
        if let Some(d) = &s.date {
            out.push_str(" — ");
            out.push_str(d);
        }
        out.push('\n');
        if !s.body.is_empty() {
            out.push('\n');
            out.push_str(&s.body);
            out.push('\n');
        }
        if i + 1 < sections.len() {
            out.push('\n');
        }
    }
    out
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib changelog:: 2>&1 | tail -15`
Expected: all 26 changelog tests pass (5 new).

- [ ] **Step 5: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/changelog.rs
git commit -m "feat(changelog): add render() for selected sections

Reconstructs Keep-A-Changelog headings (## [ver] — date) above each
section body. Optional header prepended. Empty selection returns
empty string so callers can skip printing without a branch.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 4: `fetch_changelog` + `fetch_and_show_since`

**Files:**
- Modify: `src/changelog.rs`

- [ ] **Step 1: Implement `fetch_changelog` and `fetch_and_show_since`**

Append to the production code in `src/changelog.rs`. (No automated unit test — these wrap network I/O. The end-to-end smoke test runs in Task 6 via the integration test, which exercises the bail-on-no-metadata path; the happy path is a manual smoke test documented in the commit message.)

```rust
use anyhow::{Context, Result};

pub(crate) fn fetch_changelog(repo: &str, tag: &str) -> Result<String> {
    let url = format!(
        "https://raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md"
    );
    let resp = ureq::get(&url)
        .set(
            "User-Agent",
            &format!("portpool/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .with_context(|| format!("could not fetch {url}"))?;
    resp.into_string()
        .with_context(|| format!("could not read body of {url}"))
}

/// Fetches the CHANGELOG at `current_tag`, parses, selects sections strictly
/// newer than `old_version`, and renders them with a "What's new since X:"
/// header. Returns the rendered string (or empty if no newer sections exist).
///
/// Returns `Err` only on HTTP / fetch failure so callers can decide whether
/// to swallow it. `portpool update` swallows it and prints a single-line
/// fallback message; tests can assert on the rendered text directly without
/// stdout capture.
pub(crate) fn fetch_and_show_since(
    repo: &str,
    current_tag: &str,
    old_version: &str,
) -> Result<String> {
    let content = fetch_changelog(repo, current_tag)?;
    let sections = parse_sections(&content);
    let newer = select_since(&sections, old_version);
    if newer.is_empty() {
        return Ok(String::new());
    }
    let header = format!("What's new since {old_version}:");
    Ok(render(&newer, Some(&header)))
}
```

- [ ] **Step 2: Run the suite to confirm nothing regressed**

Run: `cargo test 2>&1 | tail -5`
Expected: all tests pass; clippy + fmt clean (`cargo clippy --all-targets -- -D warnings && cargo fmt --check`).

- [ ] **Step 3: Commit**

```bash
git add src/changelog.rs
git commit -m "feat(changelog): add fetch_changelog + fetch_and_show_since

fetch_changelog hits raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md
via the existing ureq + User-Agent pattern. fetch_and_show_since is
the thin orchestrator update.rs will call after a successful rename:
parse, select_since, render with a 'What's new since X:' header,
return the rendered String. Returns Err only on HTTP failure so the
caller can decide how to surface it.

Manual smoke test:
  cargo run -- changelog --since v0.0.0  # vs an offline check after
                                          # taking the network down.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 5: CLI variant + dispatcher + module registration + integration test

This task is one atomic commit because the four pieces only compile together: the clap variant, the main-dispatch arm, the new `commands/changelog.rs` module, and the integration test that exercises the bail path. Splitting them would force a deliberately-broken intermediate state, and the project's pre-commit hooks correctly reject that.

**Files:**
- Modify: `src/cli.rs`
- Modify: `src/main.rs`
- Modify: `src/commands/mod.rs`
- Create: `src/commands/changelog.rs`
- Modify: `tests/lifecycle.rs`

- [ ] **Step 1: Add the `Changelog` variant in `src/cli.rs`**

Insert the new variant in the `Commands` enum, immediately before the existing `Uninstall` variant:

```rust
    /// Print release notes from the published CHANGELOG.
    Changelog {
        /// A specific version to print (e.g. `1.0.0` or `v1.0.0`).
        version: Option<String>,
        /// Print every release strictly newer than this version, newest first.
        #[arg(long, conflicts_with_all = ["version", "all"])]
        since: Option<String>,
        /// Print the entire CHANGELOG verbatim, including `[Unreleased]`.
        #[arg(long, conflicts_with_all = ["version", "since"])]
        all: bool,
    },
```

(The `conflicts_with_all` attributes encode the mutual exclusion at the clap layer; no runtime check needed.)

- [ ] **Step 2: Dispatch the variant in `src/main.rs`**

In the existing `match cli.command { ... }` block, add a new arm immediately before `Commands::Uninstall`:

```rust
        Commands::Changelog {
            version,
            since,
            all,
        } => {
            commands::changelog::cmd_changelog(version.as_deref(), since.as_deref(), all)?;
            Ok(ExitCode::SUCCESS)
        }
```

- [ ] **Step 3: Register the new submodule in `src/commands/mod.rs`**

Add `pub(crate) mod changelog;` to the list, alphabetically:

```rust
pub(crate) mod changelog;
pub(crate) mod clean;
pub(crate) mod compose;
...
```

- [ ] **Step 4: Write the failing integration test in `tests/lifecycle.rs`**

Append to the existing `tests/lifecycle.rs`:

```rust
#[test]
fn changelog_without_install_metadata_and_no_env_bails() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Run with $HOME pointed at an empty temp dir (no install.json) and an
    // empty PORTPOOL_REPO that explicitly cancels the default fallback.
    portpool(&repo, home_tmp.path())
        .env("PORTPOOL_REPO", "")
        .arg("changelog")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "could not determine installed version",
        ));
}
```

- [ ] **Step 5: Create `src/commands/changelog.rs`**

```rust
use crate::changelog;
use crate::update::InstallMetadata;
use anyhow::{Context, Result, bail};
use std::fs;

pub(crate) fn cmd_changelog(
    version: Option<&str>,
    since: Option<&str>,
    all: bool,
) -> Result<()> {
    let (repo, tag) = resolve_install_context()?;

    if all {
        match changelog::fetch_changelog(&repo, &tag) {
            Ok(body) => {
                print!("{body}");
                if !body.ends_with('\n') {
                    println!();
                }
            }
            Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
        }
        return Ok(());
    }

    if let Some(baseline) = since {
        match changelog::fetch_and_show_since(&repo, &tag, baseline) {
            Ok(rendered) if !rendered.is_empty() => print!("{rendered}"),
            Ok(_) => {}
            Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
        }
        return Ok(());
    }

    let target_version = version.unwrap_or(&tag);
    match changelog::fetch_changelog(&repo, &tag) {
        Ok(body) => {
            let sections = changelog::parse_sections(&body);
            match changelog::select_version(&sections, target_version) {
                Some(section) => {
                    let out = changelog::render(&[section], None);
                    print!("{out}");
                }
                None => println!("no entry found for version {target_version}"),
            }
        }
        Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
    }
    Ok(())
}

/// Resolves `(repo, tag)` for the CHANGELOG fetch.
///
/// 1. `~/.local/state/portpool/install.json` if present and parseable
/// 2. `PORTPOOL_REPO` env var + `"v" + CARGO_PKG_VERSION` if the env var is non-empty
/// 3. The literal `"bergbacher/portpool"` + `"v" + CARGO_PKG_VERSION`
///
/// An explicitly-empty `PORTPOOL_REPO` ("" not unset) skips step 3 and bails;
/// it's the integration-test escape hatch for "no resolution path exists".
fn resolve_install_context() -> Result<(String, String)> {
    let metadata_path = crate::lease::state_dir()?.join("install.json");
    if metadata_path.exists() {
        let raw = fs::read_to_string(&metadata_path)
            .with_context(|| format!("could not read {}", metadata_path.display()))?;
        if let Ok(meta) = serde_json::from_str::<InstallMetadata>(&raw) {
            return Ok((meta.repo, meta.version));
        }
    }

    let env_value = std::env::var("PORTPOOL_REPO").ok();
    let compiled_version = format!("v{}", env!("CARGO_PKG_VERSION"));
    match env_value.as_deref() {
        Some("") => bail!(
            "could not determine installed version — set PORTPOOL_REPO or reinstall via install.sh"
        ),
        Some(repo) => Ok((repo.to_string(), compiled_version)),
        None => Ok(("bergbacher/portpool".to_string(), compiled_version)),
    }
}
```

- [ ] **Step 6: Verify `InstallMetadata` is reachable**

Run: `grep -n "pub(crate) struct InstallMetadata\|pub(crate) repo\|pub(crate) version" /Users/rubens/Repositories/port-pool-orchestrator/src/update.rs | head -5`
Expected: the struct and its `repo` + `version` fields are all `pub(crate)`. (They already are — confirmed in current `src/update.rs`.)

- [ ] **Step 7: Run the integration test**

Run: `cargo test --test lifecycle changelog_without_install_metadata 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 8: Run the entire suite**

Run: `cargo test 2>&1 | tail -10`
Expected: all tests pass.

- [ ] **Step 9: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 10: Commit**

```bash
git add src/cli.rs src/main.rs src/commands/mod.rs src/commands/changelog.rs tests/lifecycle.rs
git commit -m "feat(commands): add 'portpool changelog' subcommand

cmd_changelog resolves (repo, tag) from install.json, the
PORTPOOL_REPO env var (matching install.sh's convention), or a
compiled-in default. Dispatches the four invocation forms: default
(current installed version), <version> positional, --since <ver>,
--all (raw passthrough). HTTP failures degrade to a one-line note
on stderr; the command always exits 0 on success paths.

Integration test confirms the explicit-empty-PORTPOOL_REPO bail
path used as the test escape hatch.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---


- [ ] **Step 1: Register the new submodule in `src/commands/mod.rs`**

Add `pub(crate) mod changelog;` to the list, alphabetically:

```rust
pub(crate) mod changelog;
pub(crate) mod clean;
pub(crate) mod compose;
...
```

- [ ] **Step 2: Write the failing integration test in `tests/lifecycle.rs`**

Append to the existing `tests/lifecycle.rs`:

```rust
#[test]
fn changelog_without_install_metadata_and_no_env_bails() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Run with $HOME pointed at an empty temp dir (no install.json) and an
    // empty PORTPOOL_REPO that explicitly cancels the default fallback.
    portpool(&repo, home_tmp.path())
        .env("PORTPOOL_REPO", "")
        .arg("changelog")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "could not determine installed version",
        ));
}
```

- [ ] **Step 3: Run the test to verify it fails for the right reason**

Run: `cargo test --test lifecycle changelog_without_install_metadata 2>&1 | tail -15`
Expected: FAIL — won't even compile because `cmd_changelog` doesn't exist yet.

- [ ] **Step 4: Create `src/commands/changelog.rs`**

```rust
use crate::changelog;
use crate::update::InstallMetadata;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::PathBuf;

pub(crate) fn cmd_changelog(
    version: Option<&str>,
    since: Option<&str>,
    all: bool,
) -> Result<()> {
    let (repo, tag) = resolve_install_context()?;

    if all {
        match changelog::fetch_changelog(&repo, &tag) {
            Ok(body) => {
                print!("{body}");
                if !body.ends_with('\n') {
                    println!();
                }
            }
            Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
        }
        return Ok(());
    }

    if let Some(baseline) = since {
        match changelog::fetch_and_show_since(&repo, &tag, baseline) {
            Ok(rendered) if !rendered.is_empty() => print!("{rendered}"),
            Ok(_) => {}
            Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
        }
        return Ok(());
    }

    let target_version = version.unwrap_or(&tag);
    match changelog::fetch_changelog(&repo, &tag) {
        Ok(body) => {
            let sections = changelog::parse_sections(&body);
            match changelog::select_version(&sections, target_version) {
                Some(section) => {
                    let out = changelog::render(&[section], None);
                    print!("{out}");
                }
                None => println!("no entry found for version {target_version}"),
            }
        }
        Err(e) => eprintln!("(could not fetch CHANGELOG: {e})"),
    }
    Ok(())
}

/// Resolves `(repo, tag)` for the CHANGELOG fetch.
///
/// 1. `~/.local/state/portpool/install.json` if present and parseable
/// 2. `PORTPOOL_REPO` env var + `"v" + CARGO_PKG_VERSION` if the env var is non-empty
/// 3. The literal `"bergbacher/portpool"` + `"v" + CARGO_PKG_VERSION`
///
/// An explicitly-empty `PORTPOOL_REPO` ("" not unset) skips step 3 and bails;
/// it's the integration-test escape hatch for "no resolution path exists".
fn resolve_install_context() -> Result<(String, String)> {
    let metadata_path = crate::lease::state_dir()?.join("install.json");
    if metadata_path.exists() {
        let raw = fs::read_to_string(&metadata_path)
            .with_context(|| format!("could not read {}", metadata_path.display()))?;
        if let Ok(meta) = serde_json::from_str::<InstallMetadata>(&raw) {
            return Ok((meta.repo, meta.version));
        }
    }

    let env_value = std::env::var("PORTPOOL_REPO").ok();
    let compiled_version = format!("v{}", env!("CARGO_PKG_VERSION"));
    match env_value.as_deref() {
        Some("") => {
            // Explicit empty: caller asked us not to fall through. Bail.
            bail!(
                "could not determine installed version — set PORTPOOL_REPO or reinstall via install.sh"
            );
        }
        Some(repo) => Ok((repo.to_string(), compiled_version)),
        None => Ok(("bergbacher/portpool".to_string(), compiled_version)),
    }
}

#[allow(dead_code)]
fn _silence_path_unused_warning(_: PathBuf) {}
```

(The trailing `_silence_path_unused_warning` is a placeholder dead-code annotation; remove it if `PathBuf` is in fact used. If not used, drop the `use std::path::PathBuf` import instead. Same for any other import that turns out to be unused — the steps after will surface it via clippy.)

- [ ] **Step 5: Expose `InstallMetadata` from `update.rs`**

Open `src/update.rs`. The `InstallMetadata` struct is currently `pub(crate)` and its fields are already `pub(crate)` — no change needed unless something is private. Verify with:

Run: `grep -n "pub(crate)" /Users/rubens/Repositories/port-pool-orchestrator/src/update.rs | head -10`
Expected: `pub(crate) struct InstallMetadata` and all its fields are `pub(crate)`.

- [ ] **Step 6: Run the integration test**

Run: `cargo test --test lifecycle changelog_without_install_metadata 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 7: Run the entire suite**

Run: `cargo test 2>&1 | tail -10`
Expected: all tests pass.

- [ ] **Step 8: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean. (Remove unused imports and the placeholder helper if clippy flags them.)

- [ ] **Step 9: Commit**

```bash
git add src/commands/mod.rs src/commands/changelog.rs tests/lifecycle.rs
git commit -m "feat(commands): add 'portpool changelog' subcommand

cmd_changelog resolves (repo, tag) from install.json, the
PORTPOOL_REPO env var (matching install.sh's convention), or a
compiled-in default. Dispatches the four invocation forms: default
(current installed version), <version> positional, --since <ver>,
--all (raw passthrough). HTTP failures degrade to a one-line note
on stderr; the command always exits 0 on success paths.

Integration test confirms the explicit-empty-PORTPOOL_REPO bail
path used by the test escape hatch.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 6: Integrate into `portpool update`

**Files:**
- Modify: `src/update.rs`

- [ ] **Step 1: Insert the call after the successful update path**

In `src/update.rs::check_and_apply`, locate the line:

```rust
    println!("Updated portpool: {} -> {}", meta.version, release.tag_name);
    Ok(())
}
```

Replace with:

```rust
    println!("Updated portpool: {} -> {}", meta.version, release.tag_name);

    match crate::changelog::fetch_and_show_since(
        &new_meta.repo,
        &new_meta.version,
        &meta.version,
    ) {
        Ok(rendered) if !rendered.is_empty() => print!("{rendered}"),
        Ok(_) => {}
        Err(_) => println!("(could not fetch release notes — run 'portpool changelog' later)"),
    }

    Ok(())
}
```

(`new_meta` is the struct built immediately before the metadata write; verify the variable name by grepping `let new_meta` in `update.rs`. If the variable is named differently — e.g. consumed by `serde_json::to_string_pretty(&new_meta)` — use `meta.repo` and `release.tag_name.clone()` instead, which are equivalent values.)

- [ ] **Step 2: Run the suite**

Run: `cargo test 2>&1 | tail -10`
Expected: all tests pass (no test covers the success path of update; the existing `update_check_with_metadata_pointing_at_nonexistent_repo_errors` test still bails before reaching the new code).

- [ ] **Step 3: Clippy + fmt**

Run: `cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: clean.

- [ ] **Step 4: Commit**

```bash
git add src/update.rs
git commit -m "feat(update): show release notes after successful self-update

After the atomic binary swap + metadata write, fetch CHANGELOG at the
new tag, render every section strictly newer than the old installed
version, print to stdout. Network failure degrades to a one-line
fallback ('run portpool changelog later') so a flaky connection
cannot retroactively fail a successful update.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 7: Update `install.sh`

**Files:**
- Modify: `install.sh`

- [ ] **Step 1: Append the changelog invocation**

After the existing lines:

```sh
echo "Installed portpool ${tag} to $bindir/portpool"
echo "Run 'portpool init' inside a Git repo to get started."
```

Append:

```sh

# Show release notes for the just-installed version. Silent on failure
# so a network blip cannot retroactively fail a successful install.
"$bindir/portpool" changelog 2>/dev/null || true
```

- [ ] **Step 2: Shellcheck (if available locally)**

Run: `shellcheck install.sh 2>&1 | tail -10`
Expected: no new warnings introduced by the appended lines. (If shellcheck isn't installed, skip; CI runs it.)

- [ ] **Step 3: Smoke-test the path resolution manually**

Run (in a scratch dir, NOT the project): `bash -c 'bindir="/tmp"; cmd=("$bindir/portpool"); echo "${cmd[@]}"'`
Expected: prints `/tmp/portpool`, confirming the quoting in install.sh handles `bindir` with no spaces correctly. (`install.sh` is `sh`, not `bash` — the actual call uses double quotes only, which is correct POSIX.)

- [ ] **Step 4: Commit**

```bash
git add install.sh
git commit -m "feat(install.sh): show release notes after install

Invokes 'portpool changelog' as the final step of install.sh.
Failure is non-fatal (|| true + redirected stderr) so network
problems cannot break an otherwise successful install. The just-
written install.json provides the (repo, tag) pair the binary
needs to fetch the right CHANGELOG.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Task 8: Documentation updates

**Files:**
- Modify: `docs/commands.md`
- Modify: `roadmap.md`

- [ ] **Step 1: Add `portpool changelog` to `docs/commands.md`**

Find an appropriate location alongside the other command entries (e.g., near the existing `portpool update` entry). Add:

```markdown
## portpool changelog

Print release notes from the published CHANGELOG.

```text
portpool changelog                Print the currently-installed version's section.
portpool changelog <version>      Print a specific version (e.g. v1.0.0 or 1.0.0).
portpool changelog --since <ver>  Print every release strictly newer than <ver>, newest first.
portpool changelog --all          Print the entire CHANGELOG verbatim, including [Unreleased].
```

Source: `raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md`, where `(repo, tag)` come from `~/.local/state/portpool/install.json`, the `PORTPOOL_REPO` env var, or a compiled-in default. Network failures degrade to a one-line note on stderr — the command always exits 0 on success paths.

The same machinery is invoked automatically after `portpool update` (for new sections since the previous installed version) and at the end of `install.sh` (for the just-installed version).
```

- [ ] **Step 2: Append M7 to `roadmap.md`**

Append the following milestone after M6 in `roadmap.md` (before the "## Conventions" section):

```markdown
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
```

- [ ] **Step 3: Verify the changes**

Run: `cargo build 2>&1 | tail -3`
Expected: clean (doc-only changes; build untouched).

- [ ] **Step 4: Commit**

```bash
git add docs/commands.md roadmap.md
git commit -m "docs(m7): document portpool changelog + roadmap entry

- docs/commands.md gains the four invocation forms with a note on
  source resolution and failure modes.
- roadmap.md adds M7 marked shipped 2026-05-18.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>"
```

---

## Self-review checklist (run after all 8 tasks complete)

- [ ] `cargo test` — all unit + integration tests pass
- [ ] `cargo clippy --all-targets -- -D warnings` — no warnings
- [ ] `cargo fmt --check` — no formatting drift
- [ ] `shellcheck install.sh` — no new warnings (if installed locally; CI verifies anyway)
- [ ] Spec coverage:
  - Section + parse_sections → Task 1
  - compare / select_version / select_since → Task 2
  - render → Task 3
  - fetch_changelog + fetch_and_show_since → Task 4
  - CLI surface + dispatch + cmd_changelog + resolution + integration test → Task 5 (single atomic commit)
  - update.rs integration → Task 6
  - install.sh integration → Task 7
  - Documentation → Task 8
  - Deferred resolve_install_context() extraction → recorded in spec's deferred-findings section; fold-to-docs will surface it
