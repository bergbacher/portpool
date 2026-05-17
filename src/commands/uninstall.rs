use crate::lease::state_dir;
use crate::update::InstallMetadata;
use anyhow::{Context, Result};
use dialoguer::Confirm;
use std::fs;
use std::path::PathBuf;

pub(crate) fn cmd_uninstall(yes: bool) -> Result<()> {
    let state = state_dir()?;
    let metadata_path = state.join("install.json");
    let mut targets: Vec<PathBuf> = Vec::new();
    let mut binary_target: Option<PathBuf> = None;
    let mut unmanaged_note: Option<String> = None;

    if metadata_path.exists() {
        let raw = fs::read_to_string(&metadata_path)
            .with_context(|| format!("could not read {}", metadata_path.display()))?;
        match serde_json::from_str::<InstallMetadata>(&raw) {
            Ok(meta) if meta.managed => {
                binary_target = Some(PathBuf::from(&meta.binary_path));
            }
            Ok(meta) => {
                unmanaged_note = Some(format!(
                    "install.json marks installer='{}' (managed=false) — leaving the binary at {} alone. Use your package manager to remove it.",
                    meta.installer, meta.binary_path
                ));
            }
            Err(err) => {
                unmanaged_note = Some(format!(
                    "could not parse {} ({}); leaving the binary alone",
                    metadata_path.display(),
                    err
                ));
            }
        }
    } else {
        unmanaged_note = Some(format!(
            "no install metadata at {} — this install is not managed by portpool's installer; the binary will be left alone",
            metadata_path.display()
        ));
    }

    if state.exists() {
        targets.push(state.clone());
    }
    if let Some(path) = &binary_target
        && path.exists()
    {
        targets.push(path.clone());
    }

    if targets.is_empty() {
        println!("Nothing to remove.");
        if let Some(note) = unmanaged_note {
            println!("{note}");
        }
        return Ok(());
    }

    println!("About to remove:");
    for path in &targets {
        println!("  {}", path.display());
    }
    if let Some(note) = &unmanaged_note {
        println!();
        println!("Note: {note}");
    }

    if !yes {
        let proceed = Confirm::new()
            .with_prompt("Proceed?")
            .default(false)
            .interact()
            .with_context(|| "could not read confirmation")?;
        if !proceed {
            println!("Aborted");
            return Ok(());
        }
    }

    for path in &targets {
        if path.is_dir() {
            fs::remove_dir_all(path)
                .with_context(|| format!("could not remove {}", path.display()))?;
        } else {
            fs::remove_file(path)
                .with_context(|| format!("could not remove {}", path.display()))?;
        }
        println!("Removed {}", path.display());
    }

    println!();
    println!("Done. Any .portpool.env files in your repos remain on disk — they are");
    println!("gitignored and harmless, but you can delete them manually.");
    Ok(())
}
