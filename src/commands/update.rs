use crate::lease::state_dir;
use anyhow::Result;

pub(crate) fn cmd_update(check: bool) -> Result<()> {
    let metadata = state_dir()?.join("install.json");
    if !metadata.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }
    if check {
        println!("Update checks are not wired to a release endpoint in this development build.");
    } else {
        println!("Self-update is not wired to a release endpoint in this development build.");
    }
    Ok(())
}
