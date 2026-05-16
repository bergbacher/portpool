use anyhow::{Context, Result, bail};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub(crate) struct Identity {
    pub(crate) repo_root: PathBuf,
    pub(crate) repo_id: String,
    pub(crate) repo_name: String,
    pub(crate) worktree_id: String,
    pub(crate) worktree_name: String,
    pub(crate) compose_project_name: String,
}

impl Identity {
    pub(crate) fn detect(cwd: &Path) -> Result<Self> {
        let repo_root =
            git(cwd, &["rev-parse", "--show-toplevel"]).context("current directory is not inside a Git worktree (portpool needs git to identify the repo + worktree)")?;
        let repo_root = PathBuf::from(repo_root).canonicalize()?;
        let remote = git(&repo_root, &["config", "--get", "remote.origin.url"]).ok();
        let repo_id = remote.unwrap_or_else(|| repo_root.display().to_string());
        let repo_name = repo_name(&repo_id, &repo_root);
        let worktree_id = repo_root.display().to_string();
        let worktree_name = repo_root
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("worktree")
            .to_string();
        let hash = stable_hash(&worktree_id);
        let compose_project_name =
            sanitize_compose_name(&format!("{}-{}-{}", repo_name, worktree_name, &hash[..8]));

        Ok(Self {
            repo_root,
            repo_id,
            repo_name,
            worktree_id,
            worktree_name,
            compose_project_name,
        })
    }
}

fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("failed to run git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn repo_name(repo_id: &str, repo_root: &Path) -> String {
    let candidate = repo_id
        .trim_end_matches(".git")
        .rsplit(&['/', ':'][..])
        .next()
        .filter(|value| !value.is_empty())
        .or_else(|| repo_root.file_name().and_then(|value| value.to_str()))
        .unwrap_or("repo");
    sanitize_compose_name(candidate)
}

fn sanitize_compose_name(value: &str) -> String {
    let mut output = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == '_' {
            output.push(ch);
        } else {
            output.push('-');
        }
    }
    while output.contains("--") {
        output = output.replace("--", "-");
    }
    output = output.trim_matches('-').to_string();
    if output.is_empty() {
        "portpool".to_string()
    } else {
        output
    }
}

fn stable_hash(value: &str) -> String {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_hash_is_deterministic() {
        let h1 = stable_hash("hello");
        let h2 = stable_hash("hello");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 16);
        assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn stable_hash_differs_per_input() {
        let h1 = stable_hash("hello");
        let h2 = stable_hash("world");
        assert_ne!(h1, h2);
    }

    #[test]
    fn sanitize_compose_name_lowercases() {
        assert_eq!(sanitize_compose_name("Hello"), "hello");
    }

    #[test]
    fn sanitize_compose_name_collapses_runs() {
        assert_eq!(sanitize_compose_name("a--b"), "a-b");
        assert_eq!(sanitize_compose_name("a---b"), "a-b");
        assert_eq!(sanitize_compose_name("--a--b--"), "a-b");
    }

    #[test]
    fn sanitize_compose_name_replaces_invalid() {
        assert_eq!(sanitize_compose_name("foo.bar"), "foo-bar");
    }

    #[test]
    fn sanitize_compose_name_keeps_underscores() {
        assert_eq!(sanitize_compose_name("my_service"), "my_service");
    }

    #[test]
    fn sanitize_compose_name_fallback_for_empty() {
        assert_eq!(sanitize_compose_name(""), "portpool");
    }
}
