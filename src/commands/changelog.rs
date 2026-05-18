use crate::changelog;
use crate::update::InstallMetadata;
use anyhow::{Context, Result, bail};
use std::fs;

pub(crate) fn cmd_changelog(version: Option<&str>, since: Option<&str>, all: bool) -> Result<()> {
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
///
/// TODO(P2-structural): extract this into `crate::changelog::resolve_install_context()` so it
/// lives alongside the other changelog machinery. Currently the only call site is here; revisit
/// if `portpool update --check` ever needs to display available-release notes without installing.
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
