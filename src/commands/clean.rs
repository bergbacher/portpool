use crate::app::App;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_clean(cwd: &Path, all: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = if all {
        app.db.all_leases()?
    } else {
        app.db.leases_for_worktree(&app.identity.worktree_id)?
    };
    let mut removed = 0;
    for lease in leases {
        if port_owner(lease.host_port, &lease.protocol)?.is_none() {
            removed += app.db.delete_lease(&lease)?;
        }
    }
    println!("Removed {removed} stale lease(s)");
    Ok(())
}
