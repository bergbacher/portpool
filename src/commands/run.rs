use crate::app::App;
use crate::env::env_pairs;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) fn cmd_run(cwd: &Path, command: &[String]) -> Result<i32> {
    if command.is_empty() {
        bail!("missing command after '--' (example: portpool run -- pnpm dev)");
    }
    let app = App::load(cwd)?;
    let leases = app.ensure_setup()?;
    let env = env_pairs(&app.config, &app.identity, &leases);
    run_with_env(command, &env)
}

fn run_with_env(command: &[String], env: &[(String, String)]) -> Result<i32> {
    let mut child = Command::new(&command[0]);
    child.args(&command[1..]);
    for (key, value) in env {
        child.env(key, value);
    }
    let status = child
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("failed to run {}", command[0]))?;
    Ok(status.code().unwrap_or(1))
}
