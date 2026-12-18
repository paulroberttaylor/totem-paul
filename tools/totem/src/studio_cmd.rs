//! `totem diff` and `totem pull`: compare or copy the live keymap (via ZMK Studio) into the file.

use crate::keys::{TOTEM_ROWS, pos_desc};
use crate::repo::{KEYMAP_REL, load_keymap, load_layout};
use crate::studio_diff::{BehaviorNames, Comparison, compare};
use anyhow::Result;
use std::path::Path;
use zmk_studio::{Client, Error, LockState};

pub const UNLOCK_HINT: &str =
    "The keyboard is locked: unlock it: hold the left outer thumb (DEL/NUM) and tap Q";

pub fn open_error_message(e: &Error) -> String {
    match e {
        Error::NoDevice => "No ZMK keyboard with Studio found on USB. Plug the left half in by cable (the right half has no Studio)."
            .to_string(),
        Error::Serial(_) | Error::Io(_) => format!(
            "Could not open the keyboard's Studio serial port ({e}). The zmk.studio browser tab is probably holding it: close that tab (or disconnect there) and try again."
        ),
        other => format!("Could not talk to the keyboard: {other}"),
    }
}

enum Fetched {
    Live(
        Box<zmk_studio::proto::zmk::keymap::Keymap>,
        BehaviorNames,
        bool,
    ),
    Locked,
}

fn fetch_live() -> Result<Fetched, String> {
    let mut c = Client::open_auto().map_err(|e| open_error_message(&e))?;
    let lock = c.get_lock_state().map_err(|e| open_error_message(&e))?;
    if lock == LockState::Locked {
        return Ok(Fetched::Locked);
    }
    let run = |c: &mut Client<_>| -> Result<_, Error> {
        let mut names = BehaviorNames::new();
        for id in c.list_all_behaviors()? {
            let d = c.get_behavior_details(id)?;
            names.insert(id as i32, d.display_name);
        }
        let km = c.get_keymap()?;
        let unsaved = c.check_unsaved_changes().unwrap_or(false);
        Ok((km, names, unsaved))
    };
    match run(&mut c) {
        Ok((km, names, unsaved)) => Ok(Fetched::Live(Box::new(km), names, unsaved)),
        Err(Error::Locked) => Ok(Fetched::Locked),
        Err(e) => Err(open_error_message(&e)),
    }
}

pub fn print_comparison(c: &Comparison, layout: Option<&zmk_layout::PhysicalLayout>) {
    for m in &c.mismatches {
        println!("MISMATCH: {m}");
    }
    for l in &c.layers {
        for ch in &l.changes {
            println!(
                "{} pos {} ({}): file {}  ->  keyboard {}",
                l.name,
                ch.pos,
                pos_desc(layout, ch.pos),
                ch.file.to_zmk(),
                ch.keyboard.to_zmk()
            );
        }
    }
    for (layer, pos, why) in &c.unknown {
        println!(
            "UNKNOWN: {layer} pos {} ({}): {why}",
            pos,
            pos_desc(layout, *pos)
        );
    }
    let changed: usize = c.layers.iter().map(|l| l.changes.len()).sum();
    println!(
        "{changed} difference(s); {} key(s) compared, {} not compared (mouse move/scroll etc.), {} unknown",
        c.compared,
        c.not_compared,
        c.unknown.len()
    );
}

fn get_comparison(repo: &Path) -> Result<Result<(Comparison, bool), i32>> {
    let file = load_keymap(repo)?;
    match fetch_live() {
        Ok(Fetched::Locked) => {
            eprintln!("{UNLOCK_HINT}");
            Ok(Err(2))
        }
        Err(msg) => {
            eprintln!("{msg}");
            Ok(Err(2))
        }
        Ok(Fetched::Live(km, names, unsaved)) => Ok(Ok((compare(&km, &names, &file), unsaved))),
    }
}

pub fn diff(repo: &Path) -> Result<i32> {
    let (c, unsaved) = match get_comparison(repo)? {
        Ok(v) => v,
        Err(code) => return Ok(code),
    };
    if unsaved {
        println!(
            "note: the keyboard has unsaved Studio changes (live state shown, not yet saved to flash)"
        );
    }
    let layout = load_layout(repo).ok();
    print_comparison(&c, layout.as_ref());
    Ok(i32::from(c.has_differences() || !c.unknown.is_empty()))
}

/// Apply a comparison to keymap source text; returns the new source.
pub fn apply(src: &str, c: &Comparison) -> Result<String> {
    let mut out = src.to_string();
    for l in c.layers.iter().filter(|l| !l.changes.is_empty()) {
        out = zmk_keymap::replace_layer_bindings(&out, &l.node, &l.merged, &TOTEM_ROWS)?;
    }
    Ok(out)
}

pub fn pull(repo: &Path, dry_run: bool) -> Result<i32> {
    if dry_run {
        return diff(repo);
    }
    let (c, unsaved) = match get_comparison(repo)? {
        Ok(v) => v,
        Err(code) => return Ok(code),
    };
    let layout = load_layout(repo).ok();
    print_comparison(&c, layout.as_ref());
    if !c.can_pull() {
        eprintln!("refusing to write: layer count/name mismatch or unknown bindings (see above)");
        return Ok(1);
    }
    if !c.has_differences() {
        println!("nothing to pull: {KEYMAP_REL} already matches the keyboard");
        return Ok(0);
    }
    if unsaved {
        println!("note: pulling the live state, which includes unsaved Studio changes");
    }
    let path = repo.join(KEYMAP_REL);
    let src = std::fs::read_to_string(&path)?;
    let new = apply(&src, &c)?;
    // Sanity check: the new file parses and now matches what we meant to write.
    let parsed = zmk_keymap::parse(&new)?;
    for l in &c.layers {
        let idx = parsed.layer_index(&l.node).expect("layer still present");
        anyhow::ensure!(
            parsed.layers[idx].bindings == l.merged,
            "re-parsed layer {} does not match; not writing",
            l.name
        );
    }
    std::fs::write(&path, new)?;
    let layers: Vec<&str> = c
        .layers
        .iter()
        .filter(|l| !l.changes.is_empty())
        .map(|l| l.name.as_str())
        .collect();
    println!("updated {} (layers: {})", path.display(), layers.join(", "));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_repo;
    use crate::studio_diff::{LayerDiff, PosChange};
    use zmk_keymap::Binding;

    #[test]
    fn apply_rewrites_only_changed_layers() {
        let root = test_repo();
        let src = std::fs::read_to_string(root.join(KEYMAP_REL)).unwrap();
        let km = zmk_keymap::parse(&src).unwrap();
        let mut merged = km.layers[1].bindings.clone();
        merged[0] = Binding::parse("&kp X").unwrap();
        let c = Comparison {
            layers: vec![
                LayerDiff {
                    index: 0,
                    node: km.layers[0].node.clone(),
                    name: "BASE".into(),
                    changes: vec![],
                    merged: km.layers[0].bindings.clone(),
                },
                LayerDiff {
                    index: 1,
                    node: km.layers[1].node.clone(),
                    name: "NAV".into(),
                    changes: vec![PosChange {
                        pos: 0,
                        file: km.layers[1].bindings[0].clone(),
                        keyboard: merged[0].clone(),
                    }],
                    merged,
                },
            ],
            ..Default::default()
        };
        let new = apply(&src, &c).unwrap();
        let parsed = zmk_keymap::parse(&new).unwrap();
        assert_eq!(parsed.layers[1].bindings[0].to_zmk(), "&kp X");
        assert_eq!(parsed.layers[0], km.layers[0]);
        assert_eq!(parsed.layers[2], km.layers[2]);
        // text outside the NAV bindings is untouched (comments, other layers)
        let base_start = src.find("base_layer").unwrap();
        let nav_start = src.find("nav_layer").unwrap();
        assert_eq!(&src[..nav_start], &new[..nav_start]);
        assert!(base_start < nav_start);
        let mouse = src.find("mouse_layer").unwrap();
        assert_eq!(&src[mouse..], &new[new.find("mouse_layer").unwrap()..]);
    }

    #[test]
    fn error_messages() {
        assert!(open_error_message(&Error::NoDevice).contains("left half"));
        let io = Error::Io(std::io::Error::other("busy"));
        assert!(open_error_message(&io).contains("zmk.studio browser tab"));
    }
}
