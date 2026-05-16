use crate::app::App;
use crate::commands::truncate;
use crate::lease::Lease;
use crate::process::port_owner;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_ps(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
    print_processes(&leases)
}

fn print_processes(leases: &[Lease]) -> Result<()> {
    if leases.is_empty() {
        println!("No leases found");
        return Ok(());
    }
    println!("{:<18} {:<8} OWNER", "SERVICE", "PORT");
    for lease in leases {
        let owner = port_owner(lease.host_port, &lease.protocol)?;
        println!(
            "{:<18} {:<8} {}",
            truncate(&lease.service_name, 18),
            lease.host_port,
            owner
                .map(|owner| owner.display())
                .unwrap_or_else(|| "-".to_string())
        );
    }
    Ok(())
}
