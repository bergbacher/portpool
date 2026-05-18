// Internal Keep-A-Changelog parser + fetcher + selectors + renderer.
//
// `parse_sections` is pure. `fetch_changelog` is the only function that touches the
// network. `fetch_and_show_since` is a thin orchestrator used by `portpool update`.

use anyhow::{Context, Result};
use std::cmp::Ordering;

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
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    let version = strip_v_prefix(version_raw).to_string();
    Some((version, date))
}

fn strip_v_prefix(s: &str) -> &str {
    s.strip_prefix('v').unwrap_or(s)
}

#[allow(dead_code)]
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

#[allow(dead_code)]
pub(crate) fn fetch_changelog(repo: &str, tag: &str) -> Result<String> {
    let url = format!("https://raw.githubusercontent.com/{repo}/{tag}/CHANGELOG.md");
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
#[allow(dead_code)]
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
            Section {
                version: "Unreleased".into(),
                date: None,
                body: "ahead".into(),
            },
            Section {
                version: "1.2.0".into(),
                date: Some("2026-07-01".into()),
                body: "v1.2".into(),
            },
            Section {
                version: "1.1.0".into(),
                date: Some("2026-06-01".into()),
                body: "v1.1".into(),
            },
            Section {
                version: "1.0.0".into(),
                date: Some("2026-05-17".into()),
                body: "v1.0".into(),
            },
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
}
