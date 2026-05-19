use crate::config::CONFIG_FILE;
use crate::env::ensure_gitignore;
use crate::identity::Identity;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

pub(crate) fn cmd_init(cwd: &Path) -> Result<()> {
    let identity = Identity::detect(cwd)?;
    let path = identity.repo_root.join(CONFIG_FILE);
    if path.exists() {
        bail!(".ports.yml already exists at {}", path.display());
    }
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
    fs::write(&path, sample).with_context(|| format!("failed to write {}", path.display()))?;
    ensure_gitignore(&identity.repo_root)?;
    println!("Created {}", path.display());
    Ok(())
}
