use crate::env::ENV_FILE;
use crate::identity::Identity;
use anyhow::{Context, Result};
use std::process::{Command, Stdio};

pub(crate) fn run_compose(identity: &Identity, args: &[String]) -> Result<i32> {
    let env_file = identity.repo_root.join(ENV_FILE);
    let mut command = Command::new("docker");
    command
        .arg("compose")
        .arg("--project-name")
        .arg(&identity.compose_project_name)
        .arg("--env-file")
        .arg(env_file)
        .args(args)
        .current_dir(&identity.repo_root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let status = command.status().context("failed to run docker compose")?;
    Ok(status.code().unwrap_or(1))
}
