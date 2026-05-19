pub(crate) mod changelog;
pub(crate) mod clean;
pub(crate) mod compose;
pub(crate) mod env;
pub(crate) mod forget;
pub(crate) mod init;
pub(crate) mod kill;
pub(crate) mod ps;
pub(crate) mod release;
pub(crate) mod run;
pub(crate) mod setup;
pub(crate) mod status;
pub(crate) mod uninstall;
pub(crate) mod update;

use anyhow::Result;
use std::io::{self, Write};

pub(crate) fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(input.trim(), "y" | "Y" | "yes" | "YES"))
}

pub(crate) fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_string()
    } else if max <= 1 {
        value.chars().take(max).collect()
    } else {
        let prefix: String = value.chars().take(max - 1).collect();
        format!("{prefix}…")
    }
}
