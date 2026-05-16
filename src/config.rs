use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(crate) const CONFIG_FILE: &str = ".ports.yml";

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PortConfig {
    pub(crate) services: BTreeMap<String, ServiceConfig>,
}

impl PortConfig {
    pub(crate) fn load(repo_root: &Path) -> Result<Self> {
        let path = repo_root.join(CONFIG_FILE);
        let content =
            fs::read_to_string(&path).with_context(|| format!("missing {}", path.display()))?;
        let config: PortConfig = serde_yaml::from_str(&content)
            .with_context(|| format!("failed to parse {}", path.display()))?;
        if config.services.is_empty() {
            bail!("{CONFIG_FILE} must define at least one service");
        }
        for (name, service) in &config.services {
            validate_service_name(name)?;
            if service.env.trim().is_empty() {
                bail!("service {name} has an empty env name");
            }
            if service.target == 0 {
                bail!("service {name} target port must be greater than zero");
            }
        }
        Ok(config)
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ServiceConfig {
    pub(crate) target: u16,
    pub(crate) env: String,
    pub(crate) protocol: Option<String>,
}

impl ServiceConfig {
    pub(crate) fn protocol(&self) -> &str {
        self.protocol.as_deref().unwrap_or("tcp")
    }
}

fn validate_service_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("service name cannot be empty");
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        bail!("service name {name:?} may only contain letters, numbers, '-' and '_'");
    }
    Ok(())
}
