#![allow(dead_code)]

use std::path::PathBuf;
use zmk_keymap::Keymap;

/// The repository's real keymap: the source of truth for these tests.
pub fn keymap_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../config/totem.keymap")
}

pub fn keymap() -> Keymap {
    totem_trainer::load_keymap(&keymap_path()).expect("config/totem.keymap must parse")
}
