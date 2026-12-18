//! Locating the repository and its key files.

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use zmk_keymap::Keymap;
use zmk_layout::PhysicalLayout;

pub const KEYMAP_REL: &str = "config/totem.keymap";
pub const DTSI_REL: &str = "config/boards/shields/totem/totem.dtsi";

/// Walk up from `start` to the first directory containing `config/totem.keymap`.
pub fn find_repo_from(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join(KEYMAP_REL).is_file() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

pub fn resolve_repo(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.join(KEYMAP_REL).is_file() {
            return Ok(p.to_path_buf());
        }
        bail!("{} does not contain {KEYMAP_REL}", p.display());
    }
    let cwd = std::env::current_dir()?;
    match find_repo_from(&cwd) {
        Some(p) => Ok(p),
        None => bail!(
            "could not find {KEYMAP_REL} in {} or any parent directory; run from the repo or pass --repo",
            cwd.display()
        ),
    }
}

pub fn load_keymap(repo: &Path) -> Result<Keymap> {
    Ok(zmk_keymap::parse_file(repo.join(KEYMAP_REL))?)
}

/// First physical layout of the Totem shield, if it can be read.
pub fn load_layout(repo: &Path) -> Result<PhysicalLayout> {
    let mut v = zmk_layout::parse_dtsi_file(repo.join(DTSI_REL))?;
    if v.is_empty() {
        bail!("no physical layout found in {DTSI_REL}");
    }
    Ok(v.remove(0))
}

#[cfg(test)]
pub fn test_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_repo_from_subdir() {
        let root = test_repo();
        let found = find_repo_from(&root.join("tools/totem/src")).unwrap();
        assert!(found.join(KEYMAP_REL).is_file());
        assert!(find_repo_from(Path::new("/")).is_none());
    }

    #[test]
    fn loads_real_files() {
        let root = test_repo();
        let km = load_keymap(&root).unwrap();
        assert_eq!(km.layers.len(), 8);
        assert!(km.layer("GAME").is_some());
        assert_eq!(km.hold_taps.len(), 3);
        let layout = load_layout(&root).unwrap();
        assert_eq!(layout.len(), 38);
    }
}
