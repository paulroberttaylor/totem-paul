//! Typing trainer for the Totem keyboard.
//!
//! Non-UI logic (lessons, packs, stats, keymap queries) lives in plain modules;
//! `app` holds pure UI state and update functions, `ui` renders them with ratatui.

pub mod app;
pub mod keyinfo;
pub mod labels;
pub mod layout;
pub mod lesson;
pub mod pack;
pub mod picture;
pub mod stats;
pub mod ui;

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Walk up from `start` looking for `config/totem.keymap`.
pub fn find_keymap(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|d| d.join("config").join("totem.keymap"))
        .find(|p| p.is_file())
}

/// Resolve the keymap path: explicit path, else search upwards from the current directory.
pub fn resolve_keymap_path(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        return Ok(p);
    }
    let cwd = std::env::current_dir().context("cannot read current directory")?;
    find_keymap(&cwd).with_context(|| {
        format!(
            "no config/totem.keymap found in {} or any parent; pass --keymap PATH",
            cwd.display()
        )
    })
}

/// Parse a keymap file.
pub fn load_keymap(path: &Path) -> Result<zmk_keymap::Keymap> {
    let km = zmk_keymap::parse_file(path)
        .with_context(|| format!("loading keymap {}", path.display()))?;
    anyhow::ensure!(!km.layers.is_empty(), "no layers found in keymap");
    Ok(km)
}
