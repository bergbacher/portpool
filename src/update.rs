use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InstallMetadata {
    #[serde(default = "default_schema_version")]
    pub(crate) schema_version: u32,
    pub(crate) managed: bool,
    pub(crate) installer: String,
    pub(crate) repo: String,
    pub(crate) version: String,
    pub(crate) binary_path: String,
    /// Timestamp written by whichever side last installed/updated. `install.sh` writes
    /// strict ISO-8601 (e.g., `2026-05-17T12:34:56Z`); the Rust updater writes Unix
    /// epoch seconds with a trailing `Z` (e.g., `1747526400Z`). Both forms round-trip
    /// through serde as a `String`. Treat as opaque unless you need to parse it; if a
    /// future consumer reads this field, the Rust-side format should be lifted to
    /// match `install.sh`.
    pub(crate) installed_at: String,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
}

pub(crate) fn check_and_apply(check_only: bool) -> Result<()> {
    let metadata_path = crate::lease::state_dir()?.join("install.json");
    if !metadata_path.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata_path.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }

    let raw = fs::read_to_string(&metadata_path)
        .with_context(|| format!("could not read {}", metadata_path.display()))?;
    let meta: InstallMetadata = serde_json::from_str(&raw)
        .with_context(|| format!("could not parse {}", metadata_path.display()))?;

    if !meta.managed {
        println!(
            "This install is not managed by portpool's installer; use your package manager to update."
        );
        return Ok(());
    }

    let api_url = format!("https://api.github.com/repos/{}/releases/latest", meta.repo);
    let release: GitHubRelease = ureq::get(&api_url)
        .set(
            "User-Agent",
            &format!("portpool/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .with_context(|| format!("could not reach {}", api_url))?
        .into_json()
        .with_context(|| "could not parse GitHub release JSON")?;

    if release.tag_name == meta.version {
        println!("Already up to date ({})", meta.version);
        return Ok(());
    }

    if check_only {
        println!("Update available: {} -> {}", meta.version, release.tag_name);
        return Ok(());
    }

    let target = current_target()?;
    let artifact_url = format!(
        "https://github.com/{}/releases/download/{}/portpool-{}.tar.gz",
        meta.repo, release.tag_name, target
    );
    let checksum_url = format!("{}.sha256", artifact_url);

    let tmpdir = tempfile::tempdir().with_context(|| "could not create tempdir for update")?;
    let tarball = tmpdir.path().join("portpool.tar.gz");
    download_to(&artifact_url, &tarball)?;

    let checksum_resp = ureq::get(&checksum_url)
        .set(
            "User-Agent",
            &format!("portpool/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .with_context(|| format!("could not fetch {}", checksum_url))?;
    let mut checksum_text = String::new();
    checksum_resp
        .into_reader()
        .read_to_string(&mut checksum_text)
        .with_context(|| "could not read checksum body")?;
    let expected = checksum_text
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow::anyhow!("checksum file is empty"))?;

    let actual = sha256_hex(&tarball)?;
    if !expected.eq_ignore_ascii_case(&actual) {
        bail!(
            "checksum mismatch — refusing to install. expected {}, got {}",
            expected,
            actual
        );
    }

    extract_portpool(&tarball, tmpdir.path())?;
    let staged = tmpdir.path().join("portpool");

    // Stage the binary next to the destination so the rename is on the same filesystem.
    let dest = PathBuf::from(&meta.binary_path);
    let dest_dir = dest
        .parent()
        .ok_or_else(|| anyhow::anyhow!("binary_path has no parent: {}", meta.binary_path))?;
    let near_dest = dest_dir.join(".portpool.new");
    fs::copy(&staged, &near_dest)
        .with_context(|| format!("could not stage new binary at {}", near_dest.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&near_dest)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&near_dest, perms)?;
    }
    fs::rename(&near_dest, &dest)
        .with_context(|| format!("could not atomically replace {}", dest.display()))?;

    let new_meta = InstallMetadata {
        schema_version: 1,
        managed: true,
        installer: meta.installer,
        repo: meta.repo,
        version: release.tag_name.clone(),
        binary_path: meta.binary_path,
        installed_at: now_unix_secs_z(),
    };
    let serialized = serde_json::to_string_pretty(&new_meta)
        .with_context(|| "could not serialize updated install metadata")?;
    fs::write(&metadata_path, serialized)
        .with_context(|| format!("could not write {}", metadata_path.display()))?;

    println!("Updated portpool: {} -> {}", meta.version, release.tag_name);

    match crate::changelog::fetch_and_show_since(&new_meta.repo, &release.tag_name, &meta.version) {
        Ok(rendered) if !rendered.is_empty() => print!("{rendered}"),
        Ok(_) => {}
        Err(_) => println!("(could not fetch release notes — run 'portpool changelog' later)"),
    }

    Ok(())
}

fn current_target() -> Result<&'static str> {
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        (os, arch) => bail!("no release artifact for this platform ({}/{})", os, arch),
    };
    Ok(target)
}

fn download_to(url: &str, dest: &std::path::Path) -> Result<()> {
    let resp = ureq::get(url)
        .set(
            "User-Agent",
            &format!("portpool/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .with_context(|| format!("could not fetch {}", url))?;
    let mut reader = resp.into_reader();
    let mut file =
        fs::File::create(dest).with_context(|| format!("could not create {}", dest.display()))?;
    std::io::copy(&mut reader, &mut file)
        .with_context(|| format!("could not stream {} to disk", url))?;
    Ok(())
}

fn sha256_hex(path: &std::path::Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)
        .with_context(|| format!("could not open {} for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)
        .with_context(|| format!("could not read {} for hashing", path.display()))?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn extract_portpool(tarball: &std::path::Path, into: &std::path::Path) -> Result<()> {
    use flate2::read::GzDecoder;
    let file =
        fs::File::open(tarball).with_context(|| format!("could not open {}", tarball.display()))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_path_buf();
        if path.file_name().and_then(|s| s.to_str()) == Some("portpool") {
            entry
                .unpack(into.join("portpool"))
                .with_context(|| "could not unpack portpool from tarball")?;
            return Ok(());
        }
    }
    bail!("portpool binary not found in tarball")
}

/// Returns Unix epoch seconds with a trailing `Z`. NOT ISO-8601 — see the
/// `InstallMetadata::installed_at` doc comment. Lift to true ISO-8601
/// (e.g., port Howard Hinnant's date algorithm) when a consumer needs to
/// parse this field.
fn now_unix_secs_z() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    format!("{}Z", now)
}
