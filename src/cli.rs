use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "portpool")]
#[command(version)]
#[command(about = "Stable local dev ports per Git repo and worktree")]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Commands {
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
    /// Delete every lease for a chosen worktree.
    Forget {
        /// Worktree name (as shown in `portpool status`). Optional;
        /// when omitted, opens an interactive picker.
        worktree: Option<String>,
        /// Skip the confirmation prompt.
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
    /// Print release notes from the published CHANGELOG.
    Changelog {
        /// A specific version to print (e.g. `1.0.0` or `v1.0.0`).
        version: Option<String>,
        /// Print every release strictly newer than this version, newest first.
        #[arg(long, conflicts_with_all = ["version", "all"])]
        since: Option<String>,
        /// Print the entire CHANGELOG verbatim, including `[Unreleased]`.
        #[arg(long, conflicts_with_all = ["version", "since"])]
        all: bool,
    },
    /// Remove portpool's local state, and the binary itself if it was
    /// installed by the official installer.
    Uninstall {
        /// Skip the confirmation prompt.
        #[arg(short, long)]
        yes: bool,
    },
}
