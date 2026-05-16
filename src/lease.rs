use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use std::fs;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::identity::Identity;

const FIRST_DYNAMIC_PORT: u16 = 30_000;
const LAST_DYNAMIC_PORT: u16 = 59_999;

#[derive(Debug, Clone)]
pub(crate) struct Lease {
    pub(crate) worktree_id: String,
    pub(crate) worktree_name: String,
    pub(crate) service_name: String,
    pub(crate) protocol: String,
    pub(crate) target_port: u16,
    pub(crate) host_port: u16,
}

pub(crate) struct LeaseDb {
    conn: Connection,
}

impl LeaseDb {
    pub(crate) fn open() -> Result<Self> {
        let path = state_dir()?.join("leases.sqlite");
        Self::open_at(&path)
    }

    pub(crate) fn open_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let conn =
            Connection::open(path).with_context(|| format!("failed to open {}", path.display()))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    pub(crate) fn init(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS leases (
                repo_id TEXT NOT NULL,
                worktree_id TEXT NOT NULL,
                worktree_name TEXT NOT NULL,
                service_name TEXT NOT NULL,
                protocol TEXT NOT NULL,
                target_port INTEGER NOT NULL,
                host_port INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (worktree_id, service_name, protocol)
            );

            CREATE UNIQUE INDEX IF NOT EXISTS leases_host_port_protocol
            ON leases(host_port, protocol);
            "#,
        )?;
        Ok(())
    }

    pub(crate) fn get_or_claim(
        &self,
        identity: &Identity,
        service_name: &str,
        target_port: u16,
        protocol: &str,
    ) -> Result<Lease> {
        if let Some(mut lease) = self.find(identity, service_name, protocol)? {
            if lease.target_port != target_port {
                lease.target_port = target_port;
                self.conn.execute(
                    "UPDATE leases SET target_port = ?, updated_at = ? WHERE worktree_id = ? AND service_name = ? AND protocol = ?",
                    params![
                        target_port,
                        now(),
                        identity.worktree_id,
                        service_name,
                        protocol
                    ],
                )?;
            }
            return Ok(lease);
        }

        let port = self.allocate_port(protocol)?;
        self.conn.execute(
            r#"
            INSERT INTO leases (
                repo_id, worktree_id, worktree_name, service_name,
                protocol, target_port, host_port, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                identity.repo_id,
                identity.worktree_id,
                identity.worktree_name,
                service_name,
                protocol,
                target_port,
                port,
                now()
            ],
        )?;

        self.find(identity, service_name, protocol)?
            .ok_or_else(|| anyhow!("failed to read newly-created lease"))
    }

    pub(crate) fn find(
        &self,
        identity: &Identity,
        service_name: &str,
        protocol: &str,
    ) -> Result<Option<Lease>> {
        self.conn
            .query_row(
                "SELECT repo_id, worktree_id, worktree_name, service_name, protocol, target_port, host_port, updated_at
                 FROM leases WHERE worktree_id = ? AND service_name = ? AND protocol = ?",
                params![identity.worktree_id, service_name, protocol],
                row_to_lease,
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn leases_for_worktree(&self, worktree_id: &str) -> Result<Vec<Lease>> {
        let mut stmt = self.conn.prepare(
            "SELECT repo_id, worktree_id, worktree_name, service_name, protocol, target_port, host_port, updated_at
             FROM leases WHERE worktree_id = ? ORDER BY service_name",
        )?;
        let leases = stmt
            .query_map(params![worktree_id], row_to_lease)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(leases)
    }

    pub(crate) fn all_leases(&self) -> Result<Vec<Lease>> {
        let mut stmt = self.conn.prepare(
            "SELECT repo_id, worktree_id, worktree_name, service_name, protocol, target_port, host_port, updated_at
             FROM leases ORDER BY repo_id, worktree_name, service_name",
        )?;
        let leases = stmt
            .query_map([], row_to_lease)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(leases)
    }

    pub(crate) fn release_worktree(&self, worktree_id: &str) -> Result<usize> {
        let count = self.conn.execute(
            "DELETE FROM leases WHERE worktree_id = ?",
            params![worktree_id],
        )?;
        Ok(count)
    }

    pub(crate) fn delete_lease(&self, lease: &Lease) -> Result<usize> {
        let count = self.conn.execute(
            "DELETE FROM leases WHERE worktree_id = ? AND service_name = ? AND protocol = ?",
            params![lease.worktree_id, lease.service_name, lease.protocol],
        )?;
        Ok(count)
    }

    pub(crate) fn allocate_port(&self, protocol: &str) -> Result<u16> {
        let mut candidate = FIRST_DYNAMIC_PORT;
        while candidate <= LAST_DYNAMIC_PORT {
            if self.is_claimed(candidate, protocol)? {
                candidate += 1;
                continue;
            }
            if port_is_available(candidate, protocol) {
                return Ok(candidate);
            }
            candidate += 1;
        }
        bail!(
            "no available {protocol} ports in {FIRST_DYNAMIC_PORT}-{LAST_DYNAMIC_PORT} \
             — run 'portpool status --all' to see existing leases"
        )
    }

    fn is_claimed(&self, port: u16, protocol: &str) -> Result<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM leases WHERE host_port = ? AND protocol = ? LIMIT 1",
                params![port, protocol],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }
}

fn row_to_lease(row: &rusqlite::Row) -> rusqlite::Result<Lease> {
    Ok(Lease {
        worktree_id: row.get(1)?,
        worktree_name: row.get(2)?,
        service_name: row.get(3)?,
        protocol: row.get(4)?,
        target_port: row.get::<_, i64>(5)? as u16,
        host_port: row.get::<_, i64>(6)? as u16,
    })
}

fn port_is_available(port: u16, protocol: &str) -> bool {
    match protocol {
        "tcp" => TcpListener::bind(("127.0.0.1", port)).is_ok(),
        "udp" => UdpSocket::bind(("127.0.0.1", port)).is_ok(),
        _ => false,
    }
}

pub(crate) fn state_dir() -> Result<PathBuf> {
    let home = dirs_next::home_dir().ok_or_else(|| anyhow!("could not locate home directory"))?;
    Ok(home.join(".local").join("state").join("portpool"))
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::tempdir;

    fn fixture_identity(worktree_name: &str) -> Identity {
        Identity {
            repo_root: PathBuf::from(format!("/tmp/{worktree_name}")),
            repo_id: "github.com/test/repo".to_string(),
            repo_name: "test-repo".to_string(),
            worktree_id: format!("/tmp/{worktree_name}"),
            worktree_name: worktree_name.to_string(),
            compose_project_name: format!("test-repo-{worktree_name}-deadbeef"),
        }
    }

    fn open_test_db(dir: &std::path::Path) -> LeaseDb {
        LeaseDb::open_at(dir.join("leases.sqlite").as_path()).unwrap()
    }

    #[test]
    fn open_at_creates_schema() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        // If the schema was created, all_leases should succeed (returns empty vec)
        let leases = db.all_leases().unwrap();
        assert!(leases.is_empty());
    }

    #[test]
    fn open_at_idempotent() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("leases.sqlite");
        // Opening the same path twice should not fail
        LeaseDb::open_at(&path).unwrap();
        LeaseDb::open_at(&path).unwrap();
    }

    #[test]
    fn get_or_claim_returns_same_lease_on_repeat_call() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let lease1 = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        let lease2 = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        assert_eq!(lease1.host_port, lease2.host_port);
    }

    #[test]
    fn get_or_claim_assigns_distinct_ports_to_distinct_services() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let web = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        let api = db.get_or_claim(&identity, "api", 8080, "tcp").unwrap();
        assert_ne!(web.host_port, api.host_port);
    }

    #[test]
    fn get_or_claim_assigns_distinct_ports_to_distinct_worktrees() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let id1 = fixture_identity("feature-a");
        let id2 = fixture_identity("feature-b");
        let lease1 = db.get_or_claim(&id1, "web", 3000, "tcp").unwrap();
        let lease2 = db.get_or_claim(&id2, "web", 3000, "tcp").unwrap();
        assert_ne!(lease1.host_port, lease2.host_port);
    }

    #[test]
    fn allocate_port_respects_dynamic_range() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let lease = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        assert!(
            (30_000..=59_999).contains(&lease.host_port),
            "host_port {} out of dynamic range",
            lease.host_port
        );
    }

    #[test]
    fn allocate_port_skips_claimed_ports() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let web = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        let api = db.get_or_claim(&identity, "api", 8080, "tcp").unwrap();
        // The allocator scans from FIRST_DYNAMIC_PORT upward and skips
        // any port already claimed, so the second allocation must land
        // strictly above the first (not merely "different").
        assert!(
            api.host_port > web.host_port,
            "second allocation {} should be above first {}",
            api.host_port,
            web.host_port
        );
    }

    #[test]
    fn release_worktree_deletes_only_matching_rows() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let id1 = fixture_identity("feature-a");
        let id2 = fixture_identity("feature-b");
        db.get_or_claim(&id1, "web", 3000, "tcp").unwrap();
        db.get_or_claim(&id2, "web", 3000, "tcp").unwrap();
        let removed = db.release_worktree(&id1.worktree_id).unwrap();
        assert_eq!(removed, 1);
        let remaining = db.all_leases().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].worktree_id, id2.worktree_id);
    }

    #[test]
    fn delete_lease_targets_exact_row() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let web = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        db.get_or_claim(&identity, "api", 8080, "tcp").unwrap();
        let removed = db.delete_lease(&web).unwrap();
        assert_eq!(removed, 1);
        let remaining = db.all_leases().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].service_name, "api");
    }

    #[test]
    fn all_leases_returns_every_row_sorted() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let id1 = fixture_identity("feature-a");
        let id2 = fixture_identity("feature-b");
        db.get_or_claim(&id2, "api", 8080, "tcp").unwrap();
        db.get_or_claim(&id1, "web", 3000, "tcp").unwrap();
        let leases = db.all_leases().unwrap();
        assert_eq!(leases.len(), 2);
        // ORDER BY repo_id, worktree_name, service_name — fixture_identity
        // gives both rows the same repo_id, so worktree_name decides:
        // feature-a comes before feature-b.
        assert_eq!(leases[0].worktree_name, "feature-a");
        assert_eq!(leases[0].service_name, "web");
        assert_eq!(leases[1].worktree_name, "feature-b");
        assert_eq!(leases[1].service_name, "api");
    }

    #[test]
    fn leases_for_worktree_returns_only_matching_rows() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let id1 = fixture_identity("feature-a");
        let id2 = fixture_identity("feature-b");
        db.get_or_claim(&id1, "web", 3000, "tcp").unwrap();
        db.get_or_claim(&id2, "web", 3000, "tcp").unwrap();
        let leases = db.leases_for_worktree(&id1.worktree_id).unwrap();
        assert_eq!(leases.len(), 1);
        assert_eq!(leases[0].worktree_id, id1.worktree_id);
    }

    #[test]
    fn update_target_port_on_repeat_claim() {
        let dir = tempdir().unwrap();
        let db = open_test_db(dir.path());
        let identity = fixture_identity("main");
        let lease1 = db.get_or_claim(&identity, "web", 3000, "tcp").unwrap();
        // Call again with a different target_port
        let lease2 = db.get_or_claim(&identity, "web", 4000, "tcp").unwrap();
        // host_port must stay the same
        assert_eq!(lease1.host_port, lease2.host_port);
        // target_port should be updated in the returned lease
        assert_eq!(lease2.target_port, 4000);
        // Verify persisted value via a find call
        let persisted = db.find(&identity, "web", "tcp").unwrap().unwrap();
        assert_eq!(persisted.target_port, 4000);
    }
}
