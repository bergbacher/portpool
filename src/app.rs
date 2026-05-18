use crate::config::PortConfig;
use crate::env;
use crate::identity::Identity;
use crate::lease::{Lease, LeaseDb};
use anyhow::Result;
use std::path::Path;

pub(crate) struct App {
    pub(crate) identity: Identity,
    pub(crate) config: PortConfig,
    pub(crate) db: LeaseDb,
}

impl App {
    pub(crate) fn load(cwd: &Path) -> Result<Self> {
        let identity = Identity::detect(cwd)?;
        let config = PortConfig::load(&identity.repo_root)?;
        let db = LeaseDb::open()?;
        Ok(Self {
            identity,
            config,
            db,
        })
    }

    pub(crate) fn setup(&self) -> Result<Vec<Lease>> {
        let mut leases = Vec::new();
        for (service_name, service) in &self.config.services {
            let lease = self.db.get_or_claim(
                &self.identity,
                service_name,
                service.target,
                service.protocol(),
            )?;
            leases.push(lease);
        }
        env::write_env_file(&self.identity, &self.config, &leases)?;
        env::ensure_gitignore(&self.identity.repo_root)?;
        Ok(leases)
    }

    pub(crate) fn ensure_setup(&self) -> Result<Vec<Lease>> {
        let leases = self.db.leases_for_worktree(&self.identity.worktree_id)?;
        let lease_names: std::collections::BTreeSet<&str> =
            leases.iter().map(|l| l.service_name.as_str()).collect();
        let config_names: std::collections::BTreeSet<&str> =
            self.config.services.keys().map(|s| s.as_str()).collect();
        if lease_names == config_names {
            env::write_env_file(&self.identity, &self.config, &leases)?;
            return Ok(leases);
        }
        self.setup()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServiceConfig;
    use std::collections::BTreeMap;

    fn fixture_app(home: &std::path::Path, services: Vec<&str>) -> App {
        // Build a fake identity pointed at home (so state_dir lands there)
        // and a config with the given service names.
        let identity = Identity {
            repo_root: home.to_path_buf(),
            repo_id: "test-repo".into(),
            repo_name: "test-repo".into(),
            worktree_id: home.display().to_string(),
            worktree_name: "test".into(),
            compose_project_name: "test-repo-test-deadbeef".into(),
        };
        let mut svc_map = BTreeMap::new();
        for s in services {
            svc_map.insert(
                s.to_string(),
                ServiceConfig {
                    target: 3000,
                    env: format!("{}_PORT", s.to_uppercase()),
                    protocol: None,
                },
            );
        }
        let config = PortConfig {
            services: svc_map,
            env: BTreeMap::new(),
        };
        let db = crate::lease::LeaseDb::open_at(&home.join("leases.sqlite")).unwrap();
        App {
            identity,
            config,
            db,
        }
    }

    #[test]
    fn ensure_setup_reallocates_when_service_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let app1 = fixture_app(dir.path(), vec!["web", "api"]);
        let _ = app1.setup().unwrap();
        drop(app1);

        // Reopen with a renamed service
        let app2 = fixture_app(dir.path(), vec!["web", "gateway"]);
        let leases = app2.ensure_setup().unwrap();
        let names: std::collections::BTreeSet<&str> =
            leases.iter().map(|l| l.service_name.as_str()).collect();
        assert!(names.contains("gateway"), "expected gateway in {:?}", names);
    }

    #[test]
    fn ensure_setup_skip_when_names_match() {
        let dir = tempfile::tempdir().unwrap();
        let app = fixture_app(dir.path(), vec!["web", "api"]);
        let first = app.setup().unwrap();
        let second = app.ensure_setup().unwrap();
        // Same host_ports across both calls (no reallocation)
        let ports1: Vec<u16> = first.iter().map(|l| l.host_port).collect();
        let ports2: Vec<u16> = second.iter().map(|l| l.host_port).collect();
        assert_eq!(ports1, ports2);
    }
}
