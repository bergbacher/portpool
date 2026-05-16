use crate::app::App;
use anyhow::Result;
use std::path::Path;

pub(crate) fn cmd_release(cwd: &Path) -> Result<()> {
    let app = App::load(cwd)?;
    let released = app.db.release_worktree(&app.identity.worktree_id)?;
    println!(
        "Released {released} lease(s) for {}",
        app.identity.worktree_name
    );
    Ok(())
}
