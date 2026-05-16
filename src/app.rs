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
        self.db.init()?;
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
        if leases.len() == self.config.services.len() {
            env::write_env_file(&self.identity, &self.config, &leases)?;
            return Ok(leases);
        }
        self.setup()
    }
}
