use crate::app::App;
use crate::commands::confirm;
use crate::compose::run_compose;
use crate::env::write_env_file;
use crate::lease::Lease;
use crate::process::{kill_pid, port_owner};
use anyhow::{Result, bail};
use std::path::Path;

pub(crate) fn cmd_kill(cwd: &Path, service: Option<&str>, docker: bool, yes: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
    let leases: Vec<Lease> = leases
        .into_iter()
        .filter(|lease| {
            service
                .map(|name| name == lease.service_name)
                .unwrap_or(true)
        })
        .collect();

    if leases.is_empty() && !docker {
        println!("Nothing to kill");
        return Ok(());
    }

    let mut owners = Vec::new();
    for lease in &leases {
        if let Some(owner) = port_owner(lease.host_port, &lease.protocol)? {
            owners.push((lease.clone(), owner));
        }
    }

    if owners.is_empty() && !docker {
        println!("No active host processes found");
        return Ok(());
    }

    if !yes {
        println!("About to stop:");
        for (lease, owner) in &owners {
            println!(
                "  {:<18} localhost:{:<6} {}",
                lease.service_name,
                lease.host_port,
                owner.display()
            );
        }
        if docker {
            println!(
                "  docker compose project {}",
                app.identity.compose_project_name
            );
        }
        let prompt = if docker {
            format!(
                "Kill {} process(es) and stop docker compose project {}?",
                owners.len(),
                app.identity.compose_project_name
            )
        } else {
            format!("Kill {} process(es)?", owners.len())
        };
        if !confirm(&format!("{prompt} [y/N] "))? {
            println!("Aborted");
            return Ok(());
        }
    }

    for (_, owner) in owners {
        kill_pid(owner.pid)?;
    }
    if docker {
        let args = vec!["down".to_string()];
        let all_leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
        write_env_file(&app.identity, &app.config, &all_leases)?;
        let code = run_compose(&app.identity, &args)?;
        if code != 0 {
            bail!("docker compose down exited with status {code}");
        }
    }
    Ok(())
}
