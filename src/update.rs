use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

#[allow(dead_code)]
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InstallMetadata {
    #[serde(default = "default_schema_version")]
    pub(crate) schema_version: u32,
    pub(crate) managed: bool,
    pub(crate) installer: String,
    pub(crate) repo: String,
    pub(crate) version: String,
    pub(crate) binary_path: String,
    pub(crate) installed_at: String,
}

#[allow(dead_code)]
fn default_schema_version() -> u32 {
    1
}

#[allow(dead_code)]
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

    let _ = (check_only, metadata_path); // wired in Task 2

    // Implemented in Task 2
    bail!("self-update not yet wired in this build (Task 2 of M4)")
}
