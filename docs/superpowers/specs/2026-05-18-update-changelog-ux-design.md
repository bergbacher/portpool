---
status: Approved
autonomy: hands-off
milestone: M7
---

# Installer + update changelog UX

## Motivation

After `install.sh` or `portpool update` succeeds, the user sees one line ("Installed portpool vX.Y.Z" or "Updated portpool: vX -> vY") and nothing else. They have no signal about what they just got or how to take advantage of it. The CHANGELOG.md committed to the repo is the authoritative record of what each release contains; it should reach the user automatically when they install or update.

This milestone surfaces the relevant CHANGELOG section(s) at the two install moments, and exposes the same machinery as a standalone `portpool changelog` command for on-demand inspection.

## Scope

- New module `src/changelog.rs` with HTTP fetch, Keep-A-Changelog parser, version-range selectors, renderer.
- New subcommand `portpool changelog [<version>] [--since <ver>] [--all]`.
- `portpool update` calls `changelog::fetch_and_show_since(repo, new_tag, old_version)` after the successful rename + metadata write. Fetch failure is logged as a single line and does not affect update success.
- `install.sh` appends one line that invokes `portpool changelog` after binary placement; trailing `|| true` so failure cannot break install.
- Documentation: `docs/commands.md` gains a `changelog` entry; `roadmap.md` gets an M7 section.

## Out of scope

- Persistent caching of CHANGELOG.md (re-fetch every invocation; releases are infrequent).
- Markdown rendering / ANSI colour / pager (raw Markdown to stdout is sufficient — terminals show `**bold**` literally, which is acceptable).
- Pre-release ordering (`1.0.0-rc.1`) and build metadata. The project's tag policy hasn't used them.
- `[Unreleased]` section display. Users update to a released tag; the unreleased section never represents installable state.
- Locale / i18n.
- Notes for fresh installs from `cargo install --path .` are best-effort: `portpool changelog` falls back to `bergbacher/portpool` + the compiled `CARGO_PKG_VERSION` to fetch, which works if the user is on a public release and offline-fails otherwise.

## Data source

`raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md` — fetched via `ureq` with the project's existing User-Agent pattern. No GitHub API authentication required for public repos.

The repo + tag come from:

1. `~/.local/state/portpool/install.json` (`meta.repo`, `meta.version`) if present.
2. Otherwise: `PORTPOOL_REPO` env var or the literal `"bergbacher/portpool"`, paired with `"v" + env!("CARGO_PKG_VERSION")`.
3. If neither yields a usable pair, `portpool changelog` bails with: `could not determine installed version — set PORTPOOL_REPO or reinstall via install.sh`.

For `portpool update`, the repo + new tag are already known (`meta.repo`, `release.tag_name`) and `old_version` is `meta.version` before the rewrite. The change to `update.rs` does not need to consult `install.json` a second time.

## CLI surface

```
portpool changelog                  Print release notes for the currently-installed version.
portpool changelog <version>        Print release notes for that specific version (e.g. v1.0.0 or 1.0.0).
portpool changelog --since <ver>    Print every release strictly newer than <ver>, newest first.
portpool changelog --all            Print the entire CHANGELOG.md.
```

`<version>` is mutually exclusive with `--since` and `--all`. Clap derive handles that via separate variants behind one subcommand — concretely, the `Changelog` variant carries `version: Option<String>`, `since: Option<String>`, `all: bool`, and the dispatcher in `commands/changelog.rs` enforces the mutual-exclusion with an `anyhow!` if two are given simultaneously.

### `--all` code path

`--all` is a **raw passthrough**: the dispatcher calls `fetch_changelog(repo, tag)` and prints the returned string to stdout without invoking `parse_sections` or any selector. This is the one place where `[Unreleased]` reaches the user; every other path (`select_version`, `select_since`, the inline post-update display) filters it out. Routing `--all` through the parser-then-render pipeline would suppress `[Unreleased]`, which contradicts the "show me everything" intent of the flag.

## Module contract: `src/changelog.rs`

```rust
pub(crate) struct Section {
    pub(crate) version: String,        // "1.0.0" — brackets stripped, no leading "v"
    pub(crate) date: Option<String>,   // e.g. "2026-05-17" when the heading carried one
    pub(crate) body: String,           // trimmed Markdown between this heading and the next
}

pub(crate) fn fetch_changelog(repo: &str, tag: &str) -> Result<String>;
pub(crate) fn parse_sections(content: &str) -> Vec<Section>;
pub(crate) fn select_version<'a>(sections: &'a [Section], version: &str) -> Option<&'a Section>;
pub(crate) fn select_since<'a>(sections: &'a [Section], since: &str) -> Vec<&'a Section>;
pub(crate) fn render(sections: &[&Section], header: Option<&str>) -> String;

/// One-shot helper used by `portpool update`. Fetches, parses, selects strictly-newer-than-`old_version`,
/// renders with a "What's new since {old_version}:" header. Returns the rendered string (or empty if
/// no newer sections exist) so callers can choose how to surface it; `update.rs` prints it directly,
/// and tests can assert on the rendered text without stdout capture. Returns `Err` only on HTTP /
/// fetch failure so callers can decide whether to swallow it (which `update.rs` does, by printing
/// the standard one-line fallback message).
pub(crate) fn fetch_and_show_since(repo: &str, current_tag: &str, old_version: &str) -> Result<String>;
```

## Parser rules (Keep-A-Changelog)

- A version heading is a line matching `^## \[([^\]]+)\](?:\s*[—–-]\s*(.+))?\s*$`. The em-dash (`—`), en-dash (`–`), and hyphen (`-`) are all accepted as the version/date separator. CHANGELOG.md today uses em-dash.
- `## [Unreleased]` is parsed as a `Section` but filtered out at the selector layer (it never matches `select_version` or `select_since`).
- A section body is the literal slice of the file between its heading and the next `## [...]` heading (or EOF). Leading and trailing blank lines are trimmed; interior whitespace is preserved.
- Footer link references (`[1.0.0]: https://github.com/...`) start with `[ver]:` not `## [` and are not matched as headings.
- Versions are stored without the surrounding brackets. The `v` prefix on inputs (`v1.0.0`) is stripped before comparison — `select_version("v1.0.0")` and `select_version("1.0.0")` both match the section whose stored version is `"1.0.0"`.

## Version-comparison rule

`fn compare(a: &str, b: &str) -> Ordering` strips a leading `v` from each side, splits each on `.`, parses each component as `u32`, lexicographically compares the resulting vectors. Components that fail to parse short-circuit to `Ordering::Equal` for that component (defensive — should not happen for project tags). Lengths can differ (`1.0` vs `1.0.0`); shorter is treated as if zero-padded.

## Update flow integration

In `src/update.rs::check_and_apply`, after the existing successful update path:

```rust
println!("Updated portpool: {} -> {}", meta.version, release.tag_name);

match crate::changelog::fetch_and_show_since(
    &new_meta.repo,
    &new_meta.version,
    &meta.version,
) {
    Ok(rendered) if !rendered.is_empty() => print!("{rendered}"),
    Ok(_) => {} // No sections newer than old_version — nothing to print.
    Err(_) => println!("(could not fetch release notes — run 'portpool changelog' later)"),
}
```

(Variable names match what's in the function today after the metadata struct rewrite; if `new_meta` is consumed by the time we want to call this, the equivalent values are reachable from `meta.repo` and `release.tag_name`.)

## Install script integration

Append two lines to the existing tail of `install.sh`, right after the existing `echo "Run 'portpool init' ..."` line:

```sh
# Show release notes for the just-installed version. Silent on failure
# so a network blip cannot retroactively fail a successful install.
"$bindir/portpool" changelog 2>/dev/null || true
```

## Failure model

| Failure | Behavior |
|---|---|
| HTTP fetch fails (offline, 404, rate-limited) | The `fetch_and_show_since` / `cmd_changelog` wrapper catches → prints one line if invoked from `update`, exits 0 from `changelog` with a `(could not fetch CHANGELOG)` message on stderr. Install and update both succeed regardless. |
| Parser finds no sections | Treated as empty vec → command prints nothing. No error. |
| `portpool changelog` with no resolvable (repo, tag) pair | Bails with `could not determine installed version — set PORTPOOL_REPO or reinstall via install.sh`. |
| `portpool changelog <version>` where the version is not present | Exits 0 with one line `no entry found for version X.Y.Z`. |

## Output format

After `portpool update v1.0.0 -> v1.2.0`:

```
Updated portpool: v1.0.0 -> v1.2.0

What's new since v1.0.0:

## [1.2.0] — 2026-06-10

### Added
- ...

## [1.1.0] — 2026-05-25

### Added
- ...
```

After `install.sh` (fresh install of v1.0.0):

```
Installed portpool v1.0.0 to /Users/.../bin/portpool
Run 'portpool init' inside a Git repo to get started.

## [1.0.0] — 2026-05-17

The first stable release.

### Added
- ...
```

Standalone `portpool changelog --all`: the full file is printed verbatim, including `[Unreleased]` (this is the one place we don't filter it — `--all` is "show me everything").

## File structure

| File | Change |
|---|---|
| `src/changelog.rs` | NEW: `Section`, `fetch_changelog`, `parse_sections`, `select_version`, `select_since`, `render`, `fetch_and_show_since`, version-comparison helper, unit tests |
| `src/commands/changelog.rs` | NEW: `cmd_changelog` dispatcher; reads install.json or env-var fallback; wires the four invocation forms |
| `src/commands/mod.rs` | Register `pub(crate) mod changelog` |
| `src/cli.rs` | Add `Changelog { version: Option<String>, since: Option<String>, all: bool }` variant |
| `src/main.rs` | Dispatch the `Changelog` variant to `cmd_changelog` |
| `src/app.rs` (or wherever `mod` declarations live) | Register `pub(crate) mod changelog` |
| `src/update.rs` | Insert the post-update changelog call after the rename + metadata write |
| `install.sh` | Append the `portpool changelog \|\| true` line |
| `docs/commands.md` | New entry for `portpool changelog` |
| `roadmap.md` | New M7 section |

No new external dependencies.

## Test plan

`src/changelog.rs` unit tests:

- `parse_sections_extracts_heading_and_body` — single version, body preserved
- `parse_sections_handles_multiple_versions` — three sections, bodies don't bleed
- `parse_sections_handles_unreleased` — `[Unreleased]` parses as a Section (filtered later, not at parse time)
- `parse_sections_accepts_em_dash` (existing CHANGELOG style)
- `parse_sections_accepts_hyphen_and_en_dash`
- `parse_sections_handles_no_date`
- `parse_sections_ignores_footer_link_refs`
- `parse_sections_trims_blank_lines_from_body`
- `select_version_matches_with_v_prefix`
- `select_version_matches_without_v_prefix`
- `select_version_returns_none_for_unknown`
- `select_version_skips_unreleased`
- `select_since_returns_strictly_newer_descending`
- `select_since_normalizes_v_prefix_on_both_sides`
- `select_since_filters_out_unreleased`
- `compare_handles_zero_padded_lengths`
- `compare_handles_v_prefix`
- `render_includes_optional_header`
- `render_empty_sections_returns_empty_string`
- `render_preserves_section_body_verbatim`

`tests/lifecycle.rs` integration tests (no network):
- `changelog_without_install_metadata_and_no_env_bails` — set `PORTPOOL_REPO=""`, no install.json present → assert the actionable error.
- Network-touching paths are not covered by automated tests, consistent with the project's existing CI posture.

## Documentation updates (post-implementation)

- `docs/commands.md` gains a `## portpool changelog` section listing the four invocation forms and noting that fetch failure is non-fatal.
- `roadmap.md` gets an M7 entry marked `shipped 2026-05-18` once the milestone lands.
- README is not updated for M7 — the changelog UX is implicitly discoverable on first install/update.

## Rollout

Single PR, additive. No behaviour change for users who don't update or reinstall. Existing `install.sh` and `portpool update` callers continue to see their familiar one-liner; the new lines are appended below it.

## Validator Findings (deferred)

| Severity | Lens | Location | Recommendation | Why deferred |
|---|---|---|---|---|
| P2-structural | DCC | `src/commands/changelog.rs::cmd_changelog` | Extract the three-step `(repo, tag)` fallback chain into a named `resolve_install_context() -> Result<(String, String)>` helper in `src/changelog.rs`. | Introduces a new `pub(crate)` API surface. Logic is currently used by exactly one call site; extracting it now would be speculative. Revisit if `portpool update --check` ever wants to display "what's available" without actually installing. |
