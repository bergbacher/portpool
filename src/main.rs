use anyhow::{Context, Result};
use clap::Parser;
use std::process::ExitCode;

mod app;
mod changelog;
mod cli;
mod commands;
mod compose;
mod config;
mod env;
mod identity;
mod lease;
mod process;
mod update;

use crate::cli::{Cli, Commands};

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
        Commands::Forget { worktree, yes } => {
            commands::forget::cmd_forget(&cwd, worktree.as_deref(), yes)?;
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
        Commands::Changelog {
            version,
            since,
            all,
        } => {
            commands::changelog::cmd_changelog(version.as_deref(), since.as_deref(), all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Uninstall { yes } => {
            commands::uninstall::cmd_uninstall(yes)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
