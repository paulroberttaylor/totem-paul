//! Decode a keymap read from the keyboard over ZMK Studio and compare it with the file.
//!
//! Everything here is pure: it takes protobuf structs, a behaviour-id -> display-name map
//! and the parsed `.keymap`, and returns what differs.

use crate::keys::{TOTEM_KEYS, canon_binding};
use std::collections::HashMap;
use zmk_keymap::{Binding, Keymap};
use zmk_studio::proto::zmk::keymap as pk;
use zmk_studio::usage_to_keycode;

/// Behaviour id -> display name, as reported by the keyboard.
pub type BehaviorNames = HashMap<i32, String>;

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// Studio display name -> ZMK behaviour name.
const DISPLAY_TO_ZMK: &[(&str, &str)] = &[
    ("Key Press", "kp"),
    ("Mod-Tap", "mt"),
    ("Layer-Tap", "lt"),
    ("Transparent", "trans"),
    ("None", "none"),
    ("Toggle Layer", "tog"),
    ("Momentary Layer", "mo"),
    ("To Layer", "to"),
    ("Mouse Key Press", "mkp"),
    ("Mouse Move", "mmv"),
    ("Mouse Scroll", "msc"),
    ("Studio Unlock", "studio_unlock"),
    ("Bluetooth", "bt"),
    ("Output Selection", "out"),
    ("Bootloader", "bootloader"),
    ("Reset", "sys_reset"),
    ("Key Repeat", "key_repeat"),
    ("Caps Word", "caps_word"),
    ("Sticky Key", "sk"),
    ("Sticky Layer", "sl"),
    ("Key Toggle", "kt"),
];

/// ZMK behaviour name for a Studio display name (custom hold-taps and macros matched by
/// `display-name`, then by label), if known.
pub fn zmk_behavior(display: &str, km: &Keymap) -> Option<String> {
    let n = norm(display);
    if let Some((_, z)) = DISPLAY_TO_ZMK.iter().find(|(d, _)| norm(d) == n) {
        return Some((*z).to_string());
    }
    let named = |d: &Option<String>| d.as_deref().is_some_and(|d| norm(d) == n);
    km.hold_taps
        .iter()
        .find(|h| named(&h.display_name))
        .map(|h| h.label.clone())
        .or_else(|| {
            km.macros
                .iter()
                .find(|m| named(&m.display_name))
                .map(|m| m.label.clone())
        })
        .or_else(|| {
            km.hold_taps
                .iter()
                .find(|h| norm(&h.label) == n)
                .map(|h| h.label.clone())
        })
        .or_else(|| {
            km.macros
                .iter()
                .find(|m| norm(&m.label) == n)
                .map(|m| m.label.clone())
        })
}

/// A binding as seen on the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// Fully decoded into the file's syntax.
    Decoded(Binding),
    /// Behaviour recognised (or its name guessable) but parameters can't be decoded.
    Opaque { behavior: Option<String> },
    /// Behaviour id not reported by the keyboard or not understood at all.
    Unknown(String),
}

/// Define name (or layer name) used for layer index `idx` in the file.
pub fn layer_param_name(km: &Keymap, idx: usize) -> String {
    let layer_name = km.layers.get(idx).and_then(|l| l.name.clone());
    let candidates: Vec<&String> = km
        .defines
        .iter()
        .filter(|(_, v)| v.trim().parse::<usize>().ok() == Some(idx))
        .map(|(k, _)| k)
        .collect();
    if let Some(n) = &layer_name
        && let Some(c) = candidates.iter().find(|c| c.eq_ignore_ascii_case(n))
    {
        return (*c).clone();
    }
    candidates
        .first()
        .map(|c| (*c).clone())
        .unwrap_or_else(|| idx.to_string())
}

fn mouse_button(v: u32) -> Option<&'static str> {
    Some(match v {
        1 => "LCLK",
        2 => "RCLK",
        4 => "MCLK",
        8 => "MB4",
        16 => "MB5",
        _ => return None,
    })
}

/// Decode one live binding.
pub fn decode_live(
    b: &pk::BehaviorBinding,
    names: &BehaviorNames,
    km: &Keymap,
    layer_count: usize,
) -> Live {
    let Some(display) = names.get(&b.behavior_id) else {
        return Live::Unknown(format!("behaviour id {} not reported", b.behavior_id));
    };
    let Some(z) = zmk_behavior(display, km) else {
        return Live::Unknown(format!("behaviour {display:?} is not in the name table"));
    };
    let opaque = || Live::Opaque {
        behavior: Some(z.clone()),
    };
    let key = |v: u32| usage_to_keycode(v);
    let layer = |v: u32| {
        let i = v as usize;
        (i < layer_count).then(|| layer_param_name(km, i))
    };
    let mk = |params: Vec<String>| {
        Live::Decoded(Binding {
            behavior: z.clone(),
            params,
        })
    };
    match z.as_str() {
        "trans" | "none" | "studio_unlock" | "bootloader" | "sys_reset" | "caps_word" => mk(vec![]),
        "kp" => key(b.param1).map_or_else(opaque, |k| mk(vec![k])),
        "mt" => match (key(b.param1), key(b.param2)) {
            (Some(h), Some(t)) => mk(vec![h, t]),
            _ => opaque(),
        },
        "lt" => match (layer(b.param1), key(b.param2)) {
            (Some(l), Some(t)) => mk(vec![l, t]),
            _ => opaque(),
        },
        "tog" | "mo" | "to" => layer(b.param1).map_or_else(opaque, |l| mk(vec![l])),
        "mkp" => mouse_button(b.param1).map_or_else(opaque, |m| mk(vec![m.to_string()])),
        // mmv/msc (packed values), bt, out, parameterised macros, ...: not decoded.
        name if km.hold_tap(name).is_some() => {
            let ht = km.hold_tap(name).expect("checked");
            let half = |behavior: &str, v: u32| match behavior {
                "kp" => key(v),
                "mo" | "tog" | "to" => layer(v),
                // Zero-parameter tap behaviour (a macro): the value is ignored.
                _ => Some(v.to_string()),
            };
            match (
                half(&ht.hold_behavior, b.param1),
                half(&ht.tap_behavior, b.param2),
            ) {
                (Some(h), Some(t)) => mk(vec![h, t]),
                _ => opaque(),
            }
        }
        name => match km.macros.iter().find(|m| m.label == name) {
            Some(m) if m.binding_cells == 0 => mk(vec![]),
            _ => opaque(),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosResult {
    Same,
    Changed {
        file: Binding,
        keyboard: Binding,
    },
    /// Couldn't decode but behaviour matches the file's: file binding kept.
    NotCompared,
    Unknown(String),
}

pub fn compare_binding(file: &Binding, live: &Live, km: &Keymap) -> PosResult {
    match live {
        Live::Decoded(l) => {
            if canon_binding(file, km) == canon_binding(l, km) {
                PosResult::Same
            } else {
                PosResult::Changed {
                    file: file.clone(),
                    keyboard: l.clone(),
                }
            }
        }
        Live::Opaque { behavior: Some(z) } if *z == file.behavior => PosResult::NotCompared,
        Live::Opaque { behavior } => PosResult::Unknown(format!(
            "cannot decode parameters (behaviour {})",
            behavior.as_deref().unwrap_or("?")
        )),
        Live::Unknown(why) => PosResult::Unknown(why.clone()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosChange {
    pub pos: usize,
    pub file: Binding,
    pub keyboard: Binding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerDiff {
    pub index: usize,
    /// Layer identifier used to find it in the file (devicetree node name).
    pub node: String,
    pub name: String,
    pub changes: Vec<PosChange>,
    /// The full layer as it should be written (file bindings with changes applied).
    pub merged: Vec<Binding>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub layers: Vec<LayerDiff>,
    pub mismatches: Vec<String>,
    /// (layer name, position, reason)
    pub unknown: Vec<(String, usize, String)>,
    pub not_compared: usize,
    pub compared: usize,
}

impl Comparison {
    pub fn has_differences(&self) -> bool {
        self.layers.iter().any(|l| !l.changes.is_empty()) || !self.mismatches.is_empty()
    }

    pub fn can_pull(&self) -> bool {
        self.mismatches.is_empty() && self.unknown.is_empty()
    }
}

pub fn compare(live: &pk::Keymap, names: &BehaviorNames, file: &Keymap) -> Comparison {
    let mut out = Comparison::default();
    if live.layers.len() != file.layers.len() {
        out.mismatches.push(format!(
            "layer count differs: file has {}, keyboard has {}",
            file.layers.len(),
            live.layers.len()
        ));
    }
    for (i, (ll, fl)) in live.layers.iter().zip(&file.layers).enumerate() {
        let fname = fl.name.clone().unwrap_or_else(|| fl.node.clone());
        if !ll.name.eq_ignore_ascii_case(&fname) {
            out.mismatches.push(format!(
                "layer {i} name differs: file {fname:?}, keyboard {:?}",
                ll.name
            ));
        }
        if ll.bindings.len() != fl.bindings.len() || fl.bindings.len() != TOTEM_KEYS {
            out.mismatches.push(format!(
                "layer {fname} has {} bindings in the file and {} on the keyboard (expected {TOTEM_KEYS})",
                fl.bindings.len(),
                ll.bindings.len()
            ));
            continue;
        }
        let mut ld = LayerDiff {
            index: i,
            node: fl.node.clone(),
            name: fname.clone(),
            changes: vec![],
            merged: fl.bindings.clone(),
        };
        for (pos, (lb, fb)) in ll.bindings.iter().zip(&fl.bindings).enumerate() {
            let live = decode_live(lb, names, file, live.layers.len());
            match compare_binding(fb, &live, file) {
                PosResult::Same => out.compared += 1,
                PosResult::NotCompared => out.not_compared += 1,
                PosResult::Changed { file, keyboard } => {
                    out.compared += 1;
                    ld.merged[pos] = keyboard.clone();
                    ld.changes.push(PosChange {
                        pos,
                        file,
                        keyboard,
                    });
                }
                PosResult::Unknown(why) => out.unknown.push((fname.clone(), pos, why)),
            }
        }
        out.layers.push(ld);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{load_keymap, test_repo};

    fn names() -> BehaviorNames {
        [
            (1, "Key Press"),
            (2, "Mod-Tap"),
            (3, "Layer-Tap"),
            (4, "Transparent"),
            (5, "None"),
            (6, "Toggle Layer"),
            (7, "Mouse Key Press"),
            (8, "Mouse Move"),
            (9, "Studio Unlock"),
            (10, "Tmux Prefix"),
            (11, "Pound"),
            (12, "Mystery Thing"),
            (14, "Home Row Mod (left)"),
            (15, "Home Row Mod (right)"),
            (16, "TMUX / TERM"),
            (17, "tmux"),
            (18, "Leader"),
            (19, "Leader x2"),
            (20, "Dictation"),
            (21, "Caps Word"),
            (22, "Bluetooth"),
            (23, "Output Selection"),
            (24, "Bootloader"),
        ]
        .into_iter()
        .map(|(i, n)| (i, n.to_string()))
        .collect()
    }

    fn bb(id: i32, p1: u32, p2: u32) -> pk::BehaviorBinding {
        pk::BehaviorBinding {
            behavior_id: id,
            param1: p1,
            param2: p2,
        }
    }

    fn usage(code: &str) -> u32 {
        zmk_studio::keycode_to_usage(code).unwrap()
    }

    /// Build the live keymap that exactly mirrors the file.
    fn mirror(km: &Keymap) -> pk::Keymap {
        let layers = km
            .layers
            .iter()
            .enumerate()
            .map(|(i, l)| pk::Layer {
                id: i as u32,
                name: l.name.clone().unwrap(),
                bindings: l.bindings.iter().map(|b| encode(b, km)).collect(),
            })
            .collect();
        pk::Keymap {
            layers,
            available_layers: 0,
            max_layer_name_length: 20,
        }
    }

    fn encode(b: &Binding, km: &Keymap) -> pk::BehaviorBinding {
        match (b.behavior.as_str(), b.params.as_slice()) {
            ("kp", [k]) => bb(1, usage(k), 0),
            ("mt", [h, t]) => bb(2, usage(h), usage(t)),
            ("lt", [l, t]) => bb(3, km.resolve_layer(l).unwrap() as u32, usage(t)),
            ("trans", _) => bb(4, 0, 0),
            ("none", _) => bb(5, 0, 0),
            ("tog", [l]) => bb(6, km.resolve_layer(l).unwrap() as u32, 0),
            ("mkp", [m]) => bb(
                7,
                match m.as_str() {
                    "LCLK" => 1,
                    "RCLK" => 2,
                    _ => 4,
                },
                0,
            ),
            ("mmv", _) | ("msc", _) => bb(8, 0x1234, 0),
            ("studio_unlock", _) => bb(9, 0, 0),
            ("tmux_prefix", _) => bb(10, 0, 0),
            ("pound", _) => bb(11, 0, 0),
            ("hml", [h, t]) => bb(14, usage(h), usage(t)),
            ("hmr", [h, t]) => bb(15, usage(h), usage(t)),
            ("tmux_term", [l, _]) => bb(16, km.resolve_layer(l).unwrap() as u32, 0),
            ("tmx", _) => bb(17, 0, 0),
            ("ldr", _) => bb(18, 0, 0),
            ("ldr2", _) => bb(19, 0, 0),
            ("dictate", _) => bb(20, 0, 0),
            ("caps_word", _) => bb(21, 0, 0),
            ("bt", _) => bb(22, 0, 0),
            ("out", _) => bb(23, 0, 0),
            ("bootloader", _) => bb(24, 0, 0),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn names_with_msc() -> BehaviorNames {
        let mut n = names();
        n.insert(13, "Mouse Scroll".into());
        n
    }

    fn mirror_fixed(km: &Keymap) -> pk::Keymap {
        let mut m = mirror(km);
        for (l, fl) in m.layers.iter_mut().zip(&km.layers) {
            for (b, fb) in l.bindings.iter_mut().zip(&fl.bindings) {
                if fb.behavior == "msc" {
                    b.behavior_id = 13;
                }
            }
        }
        m
    }

    #[test]
    fn mirror_has_no_differences() {
        let km = load_keymap(&test_repo()).unwrap();
        let c = compare(&mirror_fixed(&km), &names_with_msc(), &km);
        assert!(c.mismatches.is_empty(), "{:?}", c.mismatches);
        assert!(c.unknown.is_empty(), "{:?}", c.unknown);
        assert!(!c.has_differences());
        assert!(c.not_compared >= 8, "mmv/msc keys are not compared");
        assert!(c.compared > 100);
        assert!(c.can_pull());
    }

    #[test]
    fn detects_changed_key_and_hold() {
        let km = load_keymap(&test_repo()).unwrap();
        let mut live = mirror_fixed(&km);
        // BASE pos 0: Q -> X ; pos 10: &hml LALT A -> &hml LCTRL A
        live.layers[0].bindings[0] = bb(1, usage("X"), 0);
        live.layers[0].bindings[10] = bb(14, usage("LCTRL"), usage("A"));
        let c = compare(&live, &names_with_msc(), &km);
        assert!(c.has_differences());
        let base = &c.layers[0];
        assert_eq!(base.changes.len(), 2);
        assert_eq!(base.changes[0].file.to_zmk(), "&kp Q");
        assert_eq!(base.changes[0].keyboard.to_zmk(), "&kp X");
        assert_eq!(base.changes[1].file.to_zmk(), "&hml LALT A");
        assert_eq!(base.changes[1].keyboard.to_zmk(), "&hml LCTRL A");
        assert_eq!(base.merged[0].to_zmk(), "&kp X");
        assert_eq!(base.merged[1].to_zmk(), "&kp W");
        assert!(c.layers[1].changes.is_empty());
    }

    #[test]
    fn alias_spellings_are_not_differences() {
        let km = load_keymap(&test_repo()).unwrap();
        let mut live = mirror_fixed(&km);
        // The file spells it &kp RET; keyboard decodes to RET as well, but also test LCTL alias
        let f = Binding::parse("&kp LCTL").unwrap();
        let l = decode_live(&bb(1, usage("LCTRL"), 0), &names(), &km, 8);
        assert_eq!(compare_binding(&f, &l, &km), PosResult::Same);
        live.layers[0].bindings[0] = bb(1, usage("Q"), 0);
        assert!(!compare(&live, &names_with_msc(), &km).has_differences());
    }

    #[test]
    fn layer_params_use_define_names() {
        let km = load_keymap(&test_repo()).unwrap();
        let l = decode_live(&bb(3, 2, usage("DEL")), &names(), &km, 8);
        assert_eq!(l, Live::Decoded(Binding::parse("&lt NUM DEL").unwrap()));
        let t = decode_live(&bb(6, 4, 0), &names(), &km, 8);
        assert_eq!(t, Live::Decoded(Binding::parse("&tog MOUSE").unwrap()));
        let tt = decode_live(&bb(16, 6, 0), &names(), &km, 8);
        assert_eq!(
            tt,
            Live::Decoded(Binding::parse("&tmux_term TERM 0").unwrap())
        );
        // out-of-range layer cannot be decoded
        assert!(matches!(
            decode_live(&bb(6, 9, 0), &names(), &km, 8),
            Live::Opaque { .. }
        ));
    }

    #[test]
    fn macros_and_unknowns() {
        let km = load_keymap(&test_repo()).unwrap();
        assert_eq!(
            decode_live(&bb(10, 0, 0), &names(), &km, 8),
            Live::Decoded(Binding::parse("&tmux_prefix").unwrap())
        );
        // Parameterised macros are recognised but their parameters are not decoded.
        assert_eq!(
            decode_live(&bb(17, 0, 0), &names(), &km, 8),
            Live::Opaque {
                behavior: Some("tmx".into())
            }
        );
        let file_tmx = Binding::parse("&tmx Z").unwrap();
        assert_eq!(
            compare_binding(
                &file_tmx,
                &decode_live(&bb(17, 0, 0), &names(), &km, 8),
                &km
            ),
            PosResult::NotCompared
        );
        assert!(matches!(
            decode_live(&bb(12, 0, 0), &names(), &km, 8),
            Live::Unknown(_)
        ));
        assert!(matches!(
            decode_live(&bb(99, 0, 0), &names(), &km, 8),
            Live::Unknown(_)
        ));
        // unknown behaviour at a position blocks pull
        let mut live = mirror_fixed(&km);
        live.layers[1].bindings[3] = bb(12, 0, 0);
        let c = compare(&live, &names_with_msc(), &km);
        assert_eq!(c.unknown.len(), 1);
        assert_eq!(c.unknown[0].0, "NAV");
        assert_eq!(c.unknown[0].1, 3);
        assert!(!c.can_pull());
    }

    #[test]
    fn opaque_with_other_behaviour_is_unknown_but_same_behaviour_is_not_compared() {
        let km = load_keymap(&test_repo()).unwrap();
        let file_mmv = Binding::parse("&mmv MOVE_LEFT").unwrap();
        let live = decode_live(&bb(8, 0xFFFF, 0), &names(), &km, 8);
        assert_eq!(
            compare_binding(&file_mmv, &live, &km),
            PosResult::NotCompared
        );
        let file_kp = Binding::parse("&kp A").unwrap();
        assert!(matches!(
            compare_binding(&file_kp, &live, &km),
            PosResult::Unknown(_)
        ));
    }

    #[test]
    fn layer_count_and_name_mismatch() {
        let km = load_keymap(&test_repo()).unwrap();
        let mut live = mirror_fixed(&km);
        live.layers.pop();
        live.layers[1].name = "MOVE".into();
        let c = compare(&live, &names_with_msc(), &km);
        assert!(c.has_differences());
        assert!(c.mismatches.iter().any(|m| m.contains("layer count")));
        assert!(c.mismatches.iter().any(|m| m.contains("name differs")));
        assert!(!c.can_pull());
    }

    #[test]
    fn display_name_table() {
        let km = load_keymap(&test_repo()).unwrap();
        assert_eq!(zmk_behavior("Key Press", &km).as_deref(), Some("kp"));
        assert_eq!(zmk_behavior("Layer-Tap", &km).as_deref(), Some("lt"));
        assert_eq!(zmk_behavior("Reset", &km).as_deref(), Some("sys_reset"));
        assert_eq!(
            zmk_behavior("TMUX prefix", &km).as_deref(),
            Some("tmux_prefix")
        );
        assert_eq!(zmk_behavior("Nope", &km), None);
        for (display, want) in [
            ("Home Row Mod (left)", "hml"),
            ("Home Row Mod (right)", "hmr"),
            ("TMUX / TERM", "tmux_term"),
            ("tmux", "tmx"),
            ("Leader", "ldr"),
            ("Leader x2", "ldr2"),
            ("Dictation", "dictate"),
            ("Pound", "pound"),
            ("Caps Word", "caps_word"),
            ("Bluetooth", "bt"),
            ("Output Selection", "out"),
            ("Bootloader", "bootloader"),
            ("Toggle Layer", "tog"),
        ] {
            assert_eq!(
                zmk_behavior(display, &km).as_deref(),
                Some(want),
                "{display}"
            );
        }
    }
}
