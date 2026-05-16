use crate::app::App;
use crate::commands::truncate;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_status(cwd: &Path, all: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = if all {
        app.db.all_leases()?
    } else {
        app.db.leases_for_worktree(&app.identity.worktree_id)?
    };

    if leases.is_empty() {
        println!("No leases found");
        return Ok(());
    }

    println!(
        "{:<18} {:<18} {:<8} {:<9} {:<8} OWNER",
        "WORKTREE", "SERVICE", "HOST", "TARGET", "STATUS"
    );
    for lease in leases {
        let owner = port_owner(lease.host_port, &lease.protocol)?;
        let status = match &owner {
            Some(owner) if owner.known => "active",
            Some(_) => "occupied",
            None => "free",
        };
        println!(
            "{:<18} {:<18} {:<8} {:<9} {:<8} {}",
            truncate(&lease.worktree_name, 18),
            truncate(&lease.service_name, 18),
            lease.host_port,
            lease.target_port,
            status,
            owner
                .map(|owner| owner.display())
                .unwrap_or_else(|| "-".to_string())
        );
    }
    Ok(())
}
