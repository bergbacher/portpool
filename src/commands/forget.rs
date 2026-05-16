use crate::app::App;
use crate::lease::Lease;
use anyhow::{Context, Result, bail};
use dialoguer::{Confirm, MultiSelect};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn cmd_forget(cwd: &Path, worktree: Option<&str>, yes: bool) -> Result<()> {
    let app = App::load(cwd)?;
    let groups = group_by_worktree(&app.db.all_leases()?);

    if groups.is_empty() {
        println!("No worktrees recorded");
        return Ok(());
    }

    let selected: Vec<&WorktreeGroup> = match worktree {
        Some(name) => {
            let matches: Vec<&WorktreeGroup> =
                groups.iter().filter(|g| g.worktree_name == name).collect();
            match matches.len() {
                0 => bail!("no worktree found with name '{name}'"),
                1 => matches,
                n => bail!(
                    "ambiguous worktree name '{name}' — matches {n} worktrees. \
                     Run 'portpool forget' (no arg) to disambiguate interactively."
                ),
            }
        }
        None => {
            let items: Vec<String> = groups
                .iter()
                .map(|g| {
                    format!(
                        "{} ({}) — {} lease(s)",
                        g.worktree_name, g.repo_id, g.lease_count
                    )
                })
                .collect();
            let picks = MultiSelect::new()
                .with_prompt("Pick worktrees to forget")
                .items(&items)
                .interact()
                .with_context(|| "no worktree name supplied and stdin is not a terminal; pass <worktree-name> explicitly when piping")?;
            if picks.is_empty() {
                println!("Nothing to forget");
                return Ok(());
            }
            picks.iter().map(|&i| &groups[i]).collect()
        }
    };

    if !yes {
        let ok = Confirm::new()
            .with_prompt(format!(
                "Forget {} worktree(s) and their lease assignments?",
                selected.len()
            ))
            .default(false)
            .interact()
            .with_context(|| "could not read confirmation")?;
        if !ok {
            println!("Aborted");
            return Ok(());
        }
    }

    for group in selected {
        let removed = app.db.release_worktree(&group.worktree_id)?;
        println!("Forgot {removed} lease(s) for {}", group.worktree_name);
    }
    Ok(())
}

struct WorktreeGroup {
    worktree_id: String,
    worktree_name: String,
    repo_id: String,
    lease_count: usize,
}

fn group_by_worktree(leases: &[Lease]) -> Vec<WorktreeGroup> {
    let mut by_id: BTreeMap<String, WorktreeGroup> = BTreeMap::new();
    for lease in leases {
        by_id
            .entry(lease.worktree_id.clone())
            .and_modify(|g| g.lease_count += 1)
            .or_insert_with(|| WorktreeGroup {
                worktree_id: lease.worktree_id.clone(),
                worktree_name: lease.worktree_name.clone(),
                // TODO: populate from Lease.repo_id once LeaseDb exposes it on the row.
                // Lease doesn't carry repo_id by current schema; fall back to worktree_id
                // (full path) so the picker label still disambiguates same-named worktrees.
                repo_id: lease.worktree_id.clone(),
                lease_count: 1,
            });
    }
    by_id.into_values().collect()
}
