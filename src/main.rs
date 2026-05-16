use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

mod identity;

use crate::identity::Identity;

const CONFIG_FILE: &str = ".ports.yml";
const ENV_FILE: &str = ".portpool.env";
const FIRST_DYNAMIC_PORT: u16 = 30_000;
const LAST_DYNAMIC_PORT: u16 = 59_999;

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
            cmd_init(&cwd)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Setup => {
            let app = App::load(&cwd)?;
            let leases = app.setup()?;
            print_setup(&app, &leases);
            Ok(ExitCode::SUCCESS)
        }
        Commands::Env => {
            let app = App::load(&cwd)?;
            let leases = app.ensure_setup()?;
            for (key, value) in app.env_pairs(&leases) {
                println!("export {}={}", key, shell_quote(&value));
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Run { command } => {
            if command.is_empty() {
                bail!("missing command after --");
            }
            let app = App::load(&cwd)?;
            let leases = app.ensure_setup()?;
            let code = run_with_env(&command, &app.env_pairs(&leases))?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Compose { args } => {
            if args.is_empty() {
                bail!("missing docker compose command");
            }
            let app = App::load(&cwd)?;
            let leases = app.ensure_setup()?;
            let code = run_compose(&app, &leases, &args)?;
            Ok(ExitCode::from(code as u8))
        }
        Commands::Status { all } => {
            let app = App::load(&cwd)?;
            cmd_status(&app, all)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Ps => {
            let app = App::load(&cwd)?;
            let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
            print_processes(&leases)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Kill {
            service,
            docker,
            all,
            yes,
        } => {
            let app = App::load(&cwd)?;
            cmd_kill(&app, service.as_deref(), docker || all, yes)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Release => {
            let app = App::load(&cwd)?;
            let released = app.db.release_worktree(&app.identity.worktree_id)?;
            println!(
                "Released {released} lease(s) for {}",
                app.identity.worktree_name
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::Clean { all } => {
            let app = App::load(&cwd)?;
            let removed = cmd_clean(&app, all)?;
            println!("Removed {removed} stale lease(s)");
            Ok(ExitCode::SUCCESS)
        }
        Commands::Update { check } => {
            cmd_update(check)?;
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

struct App {
    identity: Identity,
    config: PortConfig,
    db: LeaseDb,
}

impl App {
    fn load(cwd: &Path) -> Result<Self> {
        let identity = Identity::detect(cwd)?;
        let config = PortConfig::load(&identity.repo_root)?;
        let db = LeaseDb::open()?;
        Ok(Self {
            identity,
            config,
            db,
        })
    }

    fn setup(&self) -> Result<Vec<Lease>> {
        self.db.init()?;
        let mut leases = Vec::new();
        for (service_name, service) in &self.config.services {
            let lease = self.db.get_or_claim(
                &self.identity,
                service_name,
                service.target,
                service.protocol(),
            )?;
            leases.push(lease);
        }
        self.write_env(&leases)?;
        ensure_gitignore(&self.identity.repo_root)?;
        Ok(leases)
    }

    fn ensure_setup(&self) -> Result<Vec<Lease>> {
        let leases = self.db.leases_for_worktree(&self.identity.worktree_id)?;
        if leases.len() == self.config.services.len() {
            self.write_env(&leases)?;
            return Ok(leases);
        }
        self.setup()
    }

    fn write_env(&self, leases: &[Lease]) -> Result<()> {
        let path = self.identity.repo_root.join(ENV_FILE);
        let mut content = String::from("# Generated by portpool. Do not edit.\n");
        for (key, value) in self.env_pairs(leases) {
            content.push_str(&key);
            content.push('=');
            content.push_str(&value);
            content.push('\n');
        }
        fs::write(&path, content).with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }

    fn env_pairs(&self, leases: &[Lease]) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        for lease in leases {
            if let Some(service) = self.config.services.get(&lease.service_name) {
                pairs.push((service.env.clone(), lease.host_port.to_string()));
            }
        }
        pairs.push((
            "COMPOSE_PROJECT_NAME".to_string(),
            self.identity.compose_project_name.clone(),
        ));
        pairs
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct PortConfig {
    services: BTreeMap<String, ServiceConfig>,
}

impl PortConfig {
    fn load(repo_root: &Path) -> Result<Self> {
        let path = repo_root.join(CONFIG_FILE);
        let content =
            fs::read_to_string(&path).with_context(|| format!("missing {}", path.display()))?;
        let config: PortConfig = serde_yaml::from_str(&content)
            .with_context(|| format!("failed to parse {}", path.display()))?;
        if config.services.is_empty() {
            bail!("{CONFIG_FILE} must define at least one service");
        }
        for (name, service) in &config.services {
            validate_service_name(name)?;
            if service.env.trim().is_empty() {
                bail!("service {name} has an empty env name");
            }
            if service.target == 0 {
                bail!("service {name} target port must be greater than zero");
            }
        }
        Ok(config)
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct ServiceConfig {
    target: u16,
    env: String,
    protocol: Option<String>,
}

impl ServiceConfig {
    fn protocol(&self) -> &str {
        self.protocol.as_deref().unwrap_or("tcp")
    }
}

#[derive(Debug, Clone)]
struct Lease {
    worktree_id: String,
    worktree_name: String,
    service_name: String,
    protocol: String,
    target_port: u16,
    host_port: u16,
}

struct LeaseDb {
    conn: Connection,
}

impl LeaseDb {
    fn open() -> Result<Self> {
        let dir = state_dir()?;
        fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
        let path = dir.join("leases.sqlite");
        let conn = Connection::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<()> {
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

    fn get_or_claim(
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

    fn find(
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

    fn leases_for_worktree(&self, worktree_id: &str) -> Result<Vec<Lease>> {
        let mut stmt = self.conn.prepare(
            "SELECT repo_id, worktree_id, worktree_name, service_name, protocol, target_port, host_port, updated_at
             FROM leases WHERE worktree_id = ? ORDER BY service_name",
        )?;
        let leases = stmt
            .query_map(params![worktree_id], row_to_lease)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(leases)
    }

    fn all_leases(&self) -> Result<Vec<Lease>> {
        let mut stmt = self.conn.prepare(
            "SELECT repo_id, worktree_id, worktree_name, service_name, protocol, target_port, host_port, updated_at
             FROM leases ORDER BY repo_id, worktree_name, service_name",
        )?;
        let leases = stmt
            .query_map([], row_to_lease)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(leases)
    }

    fn release_worktree(&self, worktree_id: &str) -> Result<usize> {
        let count = self.conn.execute(
            "DELETE FROM leases WHERE worktree_id = ?",
            params![worktree_id],
        )?;
        Ok(count)
    }

    fn delete_lease(&self, lease: &Lease) -> Result<usize> {
        let count = self.conn.execute(
            "DELETE FROM leases WHERE worktree_id = ? AND service_name = ? AND protocol = ?",
            params![lease.worktree_id, lease.service_name, lease.protocol],
        )?;
        Ok(count)
    }

    fn allocate_port(&self, protocol: &str) -> Result<u16> {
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

fn cmd_init(cwd: &Path) -> Result<()> {
    let identity = Identity::detect(cwd)?;
    let path = identity.repo_root.join(CONFIG_FILE);
    if path.exists() {
        bail!("{} already exists", path.display());
    }
    let sample = r#"services:
  web:
    target: 3000
    env: PORT

  api:
    target: 8080
    env: API_PORT
"#;
    fs::write(&path, sample).with_context(|| format!("failed to write {}", path.display()))?;
    ensure_gitignore(&identity.repo_root)?;
    println!("Created {}", path.display());
    Ok(())
}

fn cmd_status(app: &App, all: bool) -> Result<()> {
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

fn cmd_kill(app: &App, service: Option<&str>, docker: bool, yes: bool) -> Result<()> {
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
        if !confirm("Continue? [y/N] ")? {
            println!("Aborted");
            return Ok(());
        }
    }

    for (_, owner) in owners {
        kill_pid(owner.pid)?;
    }
    if docker {
        let args = vec!["down".to_string()];
        let leases = app.db.leases_for_worktree(&app.identity.worktree_id)?;
        let code = run_compose(app, &leases, &args)?;
        if code != 0 {
            bail!("docker compose down exited with status {code}");
        }
    }
    Ok(())
}

fn cmd_clean(app: &App, all: bool) -> Result<usize> {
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
    Ok(removed)
}

fn cmd_update(check: bool) -> Result<()> {
    let metadata = state_dir()?.join("install.json");
    if !metadata.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }
    if check {
        println!("Update checks are not wired to a release endpoint in this development build.");
    } else {
        println!("Self-update is not wired to a release endpoint in this development build.");
    }
    Ok(())
}

fn run_with_env(command: &[String], env: &[(String, String)]) -> Result<i32> {
    let mut child = Command::new(&command[0]);
    child.args(&command[1..]);
    for (key, value) in env {
        child.env(key, value);
    }
    let status = child
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("failed to run {}", command[0]))?;
    Ok(status.code().unwrap_or(1))
}

fn run_compose(app: &App, leases: &[Lease], args: &[String]) -> Result<i32> {
    app.write_env(leases)?;
    let env_file = app.identity.repo_root.join(ENV_FILE);
    let mut command = Command::new("docker");
    command
        .arg("compose")
        .arg("--project-name")
        .arg(&app.identity.compose_project_name)
        .arg("--env-file")
        .arg(env_file)
        .args(args)
        .current_dir(&app.identity.repo_root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let status = command.status().context("failed to run docker compose")?;
    Ok(status.code().unwrap_or(1))
}

#[derive(Debug)]
struct PortOwner {
    pid: u32,
    command: String,
    known: bool,
}

impl PortOwner {
    fn display(&self) -> String {
        if self.command.is_empty() {
            format!("pid {}", self.pid)
        } else {
            format!("{} pid {}", self.command, self.pid)
        }
    }
}

fn port_owner(port: u16, protocol: &str) -> Result<Option<PortOwner>> {
    if protocol != "tcp" {
        return Ok(None);
    }

    let output = Command::new("lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN"])
        .arg(format!("-i:{port}"))
        .arg("-FpPc")
        .output();

    let output = match output {
        Ok(output) if output.status.success() => output,
        _ => return Ok(None),
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut pid = None;
    let mut command = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse::<u32>().ok();
        } else if let Some(value) = line.strip_prefix('c') {
            command = value.to_string();
        }
    }

    Ok(pid.map(|pid| PortOwner {
        pid,
        command,
        known: true,
    }))
}

fn kill_pid(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .arg(pid.to_string())
        .status()
        .with_context(|| format!("failed to kill pid {pid}"))?;
    if !status.success() {
        bail!("kill failed for pid {pid}");
    }
    Ok(())
}

fn port_is_available(port: u16, protocol: &str) -> bool {
    match protocol {
        "tcp" => TcpListener::bind(("127.0.0.1", port)).is_ok(),
        "udp" => UdpSocket::bind(("127.0.0.1", port)).is_ok(),
        _ => false,
    }
}

fn ensure_gitignore(repo_root: &Path) -> Result<()> {
    let path = repo_root.join(".gitignore");
    let entry = ENV_FILE;
    let existing = fs::read_to_string(&path).unwrap_or_default();
    if existing.lines().any(|line| line.trim() == entry) {
        return Ok(());
    }
    let mut content = existing;
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(entry);
    content.push('\n');
    fs::write(&path, content).with_context(|| format!("failed to update {}", path.display()))?;
    Ok(())
}

fn state_dir() -> Result<PathBuf> {
    let home = dirs_next::home_dir().ok_or_else(|| anyhow!("could not locate home directory"))?;
    Ok(home.join(".local").join("state").join("portpool"))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_-./:".contains(ch))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_string()
    } else if max <= 1 {
        value.chars().take(max).collect()
    } else {
        let prefix: String = value.chars().take(max - 1).collect();
        format!("{prefix}…")
    }
}

fn validate_service_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("service name cannot be empty");
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        bail!("service name {name:?} may only contain letters, numbers, '-' and '_'");
    }
    Ok(())
}

fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(input.trim(), "y" | "Y" | "yes" | "YES"))
}
