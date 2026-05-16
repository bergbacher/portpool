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
        bail!("no available {protocol} ports in {FIRST_DYNAMIC_PORT}-{LAST_DYNAMIC_PORT}")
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
