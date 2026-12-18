//! Keymap-derived knowledge: what each binding types, which layer a character
//! lives on, and which key to hold to reach that layer.

use std::collections::HashMap;
use zmk_keymap::{Binding, Combo, Keymap, keycode_char};

/// Number of keys on the Totem.
pub const TOTEM_KEYS: usize = 38;

/// Character typed by a ZMK keycode, including RET/TAB (which `keycode_char` omits).
pub fn code_char(code: &str) -> Option<char> {
    match code {
        "RET" | "ENTER" | "RETURN" => Some('\n'),
        "TAB" => Some('\t'),
        c => keycode_char(c),
    }
}

/// Character typed when this binding is tapped (`kp`, or the tap of a hold-tap such as
/// `mt`, `lt`, or a custom `hml`/`hmr` from the keymap).
pub fn binding_char(km: &Keymap, b: &Binding) -> Option<char> {
    km.tap_key(b).as_deref().and_then(code_char)
}

/// Display name of a layer: its `display-name`, else its node name.
pub fn layer_name(km: &Keymap, idx: usize) -> String {
    km.layers
        .get(idx)
        .map(|l| l.name.clone().unwrap_or_else(|| l.node.clone()))
        .unwrap_or_default()
}

/// Position on BASE (layer 0) of the key you hold to reach `layer`: `&lt LAYER x`,
/// `&mo LAYER`, or a custom hold-tap whose hold is a layer (`&tmux_term TERM 0`).
pub fn hold_key_for_layer(km: &Keymap, layer: usize) -> Option<usize> {
    let base = km.layers.first()?;
    base.bindings.iter().position(|b| {
        if b.behavior == "mo" {
            return b.params.first().and_then(|p| km.resolve_layer(p)) == Some(layer);
        }
        km.hold_layer(b) == Some(layer)
    })
}

/// Name of the layer held by the BASE key at `pos`, if it holds one.
pub fn hold_layer_name(km: &Keymap, pos: usize) -> Option<String> {
    let b = km.layers.first()?.bindings.get(pos)?;
    km.hold_layer(b).map(|l| layer_name(km, l))
}

/// How a layer is reached from BASE.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// BASE itself.
    Always,
    /// Hold this BASE position.
    Hold(usize),
    /// Conditional layer: hold all of these BASE positions together (`NAV`+`SYM` -> `ADJUST`).
    Chord(Vec<usize>),
    /// Toggle / combo only.
    Other,
}

/// Work out how `layer` is reached, including conditional layers.
pub fn reach(km: &Keymap, layer: usize) -> Reach {
    if layer == 0 {
        return Reach::Always;
    }
    if let Some(p) = hold_key_for_layer(km, layer) {
        return Reach::Hold(p);
    }
    if let Some(req) = km.conditional_requirements(layer) {
        let keys: Vec<usize> = req
            .iter()
            .filter_map(|l| hold_key_for_layer(km, *l))
            .collect();
        if !keys.is_empty() && keys.len() == req.len() {
            return Reach::Chord(keys);
        }
    }
    Reach::Other
}

/// Positions on BASE of keys whose hold is Shift (`&mt SHIFT x`, `&hml LSHFT x`).
pub fn shift_hold_keys(km: &Keymap) -> Vec<usize> {
    let Some(base) = km.layers.first() else {
        return vec![];
    };
    base.bindings
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            matches!(
                km.hold_of(b),
                Some(zmk_keymap::Action::Modifier(m))
                    if matches!(m.as_str(), "LSHFT" | "RSHFT" | "LSHIFT" | "RSHIFT")
            )
        })
        .map(|(i, _)| i)
        .collect()
}

/// Where to find a character on the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// Layer to display.
    pub layer: usize,
    /// Key position on that layer.
    pub pos: usize,
    /// Needs Shift on top (uppercase letter).
    pub shift: bool,
    /// BASE position of the key to hold for this layer (None on BASE or unreachable).
    pub hold: Option<usize>,
    /// Key positions of a combo that also types it, if any.
    pub combo: Option<Vec<usize>>,
}

/// Combo that outputs `c` (a `&kp` combo; ignores layer restrictions).
pub fn combo_for_char(km: &Keymap, c: char) -> Option<&Combo> {
    km.combos
        .iter()
        .find(|cb| cb.binding.behavior == "kp" && binding_char(km, &cb.binding) == Some(c))
}

fn is_digit_class(c: char) -> bool {
    c.is_ascii_digit()
}

/// Which layer produces `c`, and where on it.
///
/// BASE wins. Otherwise the layers that type it are ranked by how many characters
/// of the same class (digit / non-digit) they carry, so `-` resolves to the symbol
/// layer and `7` to the number layer even though both layers type some of each.
/// Layers with a known hold key are preferred over unreachable ones.
pub fn locate(km: &Keymap, c: char) -> Option<Located> {
    let (target, shift) = if c.is_ascii_uppercase() {
        (c.to_ascii_lowercase(), true)
    } else {
        (c, false)
    };
    let combo = combo_for_char(km, target).map(|cb| cb.key_positions.clone());
    let at = |layer: usize| -> Option<usize> {
        km.layers[layer]
            .bindings
            .iter()
            .position(|b| binding_char(km, b) == Some(target))
    };

    if let Some(pos) = at(0) {
        return Some(Located {
            layer: 0,
            pos,
            shift,
            hold: None,
            combo,
        });
    }

    let mut cands: Vec<(usize, usize, usize, bool)> = Vec::new(); // layer, pos, score, reachable
    let mut best: Option<(usize, usize, usize, bool)> = None;
    for layer in 1..km.layers.len() {
        let Some(pos) = at(layer) else { continue };
        let score = km.layers[layer]
            .bindings
            .iter()
            .filter_map(|b| binding_char(km, b))
            .filter(|ch| is_digit_class(*ch) == is_digit_class(target))
            .count();
        let reachable = hold_key_for_layer(km, layer).is_some();
        cands.push((layer, pos, score, reachable));
    }
    for cand in cands {
        let better = match best {
            None => true,
            Some(b) => (cand.3, cand.2) > (b.3, b.2),
        };
        if better {
            best = Some(cand);
        }
    }
    if let Some((layer, pos, _, _)) = best {
        return Some(Located {
            layer,
            pos,
            shift,
            hold: hold_key_for_layer(km, layer),
            combo,
        });
    }
    // Only reachable through a combo.
    combo.map(|positions| Located {
        layer: 0,
        pos: positions.first().copied().unwrap_or(0),
        shift,
        hold: None,
        combo: Some(positions),
    })
}

/// Position of `c` on a specific layer (for highlighting the last key pressed).
pub fn position_on_layer(km: &Keymap, layer: usize, c: char) -> Option<usize> {
    let target = c.to_ascii_lowercase();
    km.layers
        .get(layer)?
        .bindings
        .iter()
        .position(|b| binding_char(km, b) == Some(target) || binding_char(km, b) == Some(c))
}

/// Every typeable character on a layer with its position.
pub fn typeable_on_layer(km: &Keymap, layer: usize) -> HashMap<usize, char> {
    km.layers
        .get(layer)
        .map(|l| {
            l.bindings
                .iter()
                .enumerate()
                .filter_map(|(i, b)| binding_char(km, b).map(|c| (i, c)))
                .collect()
        })
        .unwrap_or_default()
}
