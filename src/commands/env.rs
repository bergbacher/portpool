use crate::app::App;
use crate::env::{env_pairs, shell_quote};
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_env(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.ensure_setup()?;
    for (key, value) in env_pairs(&app.config, &app.identity, &leases) {
        println!("export {}={}", key, shell_quote(&value));
    }
    Ok(())
}
