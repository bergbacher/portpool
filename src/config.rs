use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(crate) const CONFIG_FILE: &str = ".ports.yml";

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct PortConfig {
    pub(crate) services: BTreeMap<String, ServiceConfig>,
    #[serde(default)]
    pub(crate) env: BTreeMap<String, String>,
}

impl PortConfig {
    pub(crate) fn load(repo_root: &Path) -> Result<Self> {
        let path = repo_root.join(CONFIG_FILE);
        let content = fs::read_to_string(&path).with_context(|| {
            format!(
                "no .ports.yml found at {} — run 'portpool init' to create one",
                path.display()
            )
        })?;
        let config: PortConfig = serde_yaml::from_str(&content)
            .with_context(|| format!("could not parse {} as YAML", path.display()))?;
        if config.services.is_empty() {
            bail!(".ports.yml must define at least one service under 'services:'");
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write_config(dir: &std::path::Path, content: &str) {
        fs::write(dir.join(CONFIG_FILE), content).unwrap();
    }

    #[test]
    fn loads_valid_config() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert_eq!(config.services.len(), 1);
        let svc = &config.services["web"];
        assert_eq!(svc.target, 3000);
        assert_eq!(svc.env, "PORT");
    }

    #[test]
    fn rejects_empty_services_map() {
        let dir = tempdir().unwrap();
        write_config(dir.path(), "services: {}\n");
        let result = PortConfig::load(dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("at least one service"), "unexpected: {msg}");
    }

    #[test]
    fn rejects_missing_required_field() {
        let dir = tempdir().unwrap();
        // Missing `env` field — serde_yaml should fail to parse
        write_config(dir.path(), "services:\n  web:\n    target: 3000\n");
        let result = PortConfig::load(dir.path());
        assert!(result.is_err());
    }

    #[test]
    fn rejects_empty_env_name() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: ''\n",
        );
        let result = PortConfig::load(dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("empty env name"), "unexpected: {msg}");
    }

    #[test]
    fn rejects_zero_target_port() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 0\n    env: PORT\n",
        );
        let result = PortConfig::load(dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("target port must be greater than zero"),
            "unexpected: {msg}"
        );
    }

    #[test]
    fn rejects_invalid_service_name() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  'bad name!':\n    target: 3000\n    env: PORT\n",
        );
        let result = PortConfig::load(dir.path());
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("may only contain"), "unexpected: {msg}");
    }

    #[test]
    fn accepts_underscores_and_dashes_in_service_name() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  my-service_1:\n    target: 8080\n    env: API_PORT\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert!(config.services.contains_key("my-service_1"));
    }

    #[test]
    fn default_protocol_is_tcp() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert_eq!(config.services["web"].protocol(), "tcp");
    }

    #[test]
    fn custom_protocol_preserved() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  dns:\n    target: 53\n    env: DNS_PORT\n    protocol: udp\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert_eq!(config.services["dns"].protocol(), "udp");
    }

    #[test]
    fn loads_config_with_empty_env_block() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv: {}\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert!(config.env.is_empty());
    }

    #[test]
    fn loads_config_without_env_block() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert!(config.env.is_empty());
    }

    #[test]
    fn loads_config_with_env_entries_present() {
        let dir = tempdir().unwrap();
        write_config(
            dir.path(),
            "services:\n  web:\n    target: 3000\n    env: PORT\nenv:\n  APP_URL: \"http://localhost:${PORT}\"\n",
        );
        let config = PortConfig::load(dir.path()).unwrap();
        assert_eq!(config.env.len(), 1);
        assert_eq!(
            config.env.get("APP_URL").unwrap(),
            "http://localhost:${PORT}"
        );
    }
}
