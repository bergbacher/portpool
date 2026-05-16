use anyhow::{Context, Result, bail};
use std::process::Command;

#[derive(Debug)]
pub(crate) struct PortOwner {
    pub(crate) pid: u32,
    pub(crate) command: String,
    pub(crate) known: bool,
}

impl PortOwner {
    pub(crate) fn display(&self) -> String {
        if self.command.is_empty() {
            format!("pid {}", self.pid)
        } else {
            format!("{} pid {}", self.command, self.pid)
        }
    }
}

pub(crate) fn port_owner(port: u16, protocol: &str) -> Result<Option<PortOwner>> {
    if protocol != "tcp" {
        return Ok(None);
    }

    let output = Command::new("lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN"])
        .arg(format!("-i:{port}"))
        .arg("-FpPc")
        .output();

    let output = match output {
        Ok(output) if output.status.success() => output,
        _ => return Ok(None),
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut pid = None;
    let mut command = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse::<u32>().ok();
        } else if let Some(value) = line.strip_prefix('c') {
            command = value.to_string();
        }
    }

    Ok(pid.map(|pid| PortOwner {
        pid,
        command,
        known: true,
    }))
}

pub(crate) fn kill_pid(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .arg(pid.to_string())
        .status()
        .with_context(|| format!("failed to kill pid {pid}"))?;
    if !status.success() {
        bail!("kill failed for pid {pid}");
    }
    Ok(())
}
