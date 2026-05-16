use crate::app::App;
use crate::env::ENV_FILE;
use crate::lease::Lease;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_setup(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let leases = app.setup()?;
    print_setup(&app, &leases);
    Ok(())
}

fn print_setup(app: &App, leases: &[Lease]) {
    println!(
        "Portpool setup complete for {} / {}",
        app.identity.repo_name, app.identity.worktree_name
    );
    println!();
    println!("{:<18} {:<12} {:<8} TARGET", "SERVICE", "ENV", "HOST");
    for lease in leases {
        let env = app
            .config
            .services
            .get(&lease.service_name)
            .map(|service| service.env.as_str())
            .unwrap_or("-");
        println!(
            "{:<18} {:<12} {:<8} {}",
            lease.service_name, env, lease.host_port, lease.target_port
        );
    }
    println!();
    println!("Docker project:");
    println!("{}", app.identity.compose_project_name);
    println!();
    println!("Generated:");
    println!("{ENV_FILE}");
}
