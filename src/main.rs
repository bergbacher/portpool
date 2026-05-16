use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::process::ExitCode;

mod app;
mod commands;
mod compose;
mod config;
mod env;
mod identity;
mod lease;
mod process;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir().context("failed to read current directory")?;

    match cli.command {
        Commands::Init => {
            commands::init::cmd_init(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Setup => {
            commands::setup::cmd_setup(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Env => {
            commands::env::cmd_env(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Run { command } => {
            let code = commands::run::cmd_run(&cwd, &command)?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Compose { args } => {
            let code = commands::compose::cmd_compose(&cwd, &args)?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Status { all } => {
            commands::status::cmd_status(&cwd, all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Ps => {
            commands::ps::cmd_ps(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Kill {
            service,
            docker,
            all,
            yes,
        } => {
            commands::kill::cmd_kill(&cwd, service.as_deref(), docker || all, yes)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Release => {
            commands::release::cmd_release(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Clean { all } => {
            commands::clean::cmd_clean(&cwd, all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Update { check } => {
            commands::update::cmd_update(check)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "portpool")]
#[command(version)]
#[command(about = "Stable local dev ports per Git repo and worktree")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create a .ports.yml config in the current repo.
    Init,
    /// Allocate or reuse ports for this worktree and write .portpool.env.
    Setup,
    /// Print shell exports for this worktree.
    Env,
    /// Run a command with this worktree's port env injected.
    Run {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Run docker compose with this worktree's project name and env file.
    Compose {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Show leases, active processes, and conflicts.
    Status {
        /// Show leases for all known worktrees.
        #[arg(long)]
        all: bool,
    },
    /// Show host processes using this worktree's assigned ports.
    Ps,
    /// Kill processes using this worktree's assigned ports.
    Kill {
        /// Optional service name to kill.
        service: Option<String>,
        /// Also stop this worktree's Docker Compose project.
        #[arg(long)]
        docker: bool,
        /// Kill host processes and stop Docker for this worktree.
        #[arg(long)]
        all: bool,
        /// Do not ask for confirmation.
        #[arg(short, long)]
        yes: bool,
    },
    /// Release this worktree's leases without killing processes.
    Release,
    /// Remove stale leases.
    Clean {
        /// Clean all worktrees instead of only the current one.
        #[arg(long)]
        all: bool,
    },
    /// Self-update when installed through the official installer.
    Update {
        /// Only check whether an update is available.
        #[arg(long)]
        check: bool,
    },
}
