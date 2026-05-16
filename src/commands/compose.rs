use crate::app::App;
use crate::compose::run_compose;
use anyhow::{Result, bail};
use std::path::Path;

pub(crate) fn cmd_compose(cwd: &Path, args: &[String]) -> Result<i32> {
    if args.is_empty() {
        bail!("missing docker compose subcommand (example: portpool compose up)");
    }
    let app = App::load(cwd)?;
    let _leases = app.ensure_setup()?;
    run_compose(&app.identity, args)
}
