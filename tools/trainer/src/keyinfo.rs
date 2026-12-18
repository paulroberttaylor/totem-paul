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

/// Character typed when this binding is tapped (`kp`, or the tap of `mt`/`lt`).
pub fn binding_char(b: &Binding) -> Option<char> {
    b.tap().and_then(code_char)
}

/// Display name of a layer: its `display-name`, else its node name.
pub fn layer_name(km: &Keymap, idx: usize) -> String {
    km.layers
        .get(idx)
        .map(|l| l.name.clone().unwrap_or_else(|| l.node.clone()))
        .unwrap_or_default()
}

/// Position on BASE (layer 0) of the key you hold to reach `layer`
/// (`&lt LAYER x` or `&mo LAYER`).
pub fn hold_key_for_layer(km: &Keymap, layer: usize) -> Option<usize> {
    let base = km.layers.first()?;
    base.bindings
        .iter()
        .position(|b| match b.behavior.as_str() {
            "lt" | "mo" => b
                .params
                .first()
                .and_then(|p| km.resolve_layer(p))
                .is_some_and(|l| l == layer),
            _ => false,
        })
}

/// Positions on BASE of `&mt SHIFT x` keys (hold to shift).
pub fn shift_hold_keys(km: &Keymap) -> Vec<usize> {
    let Some(base) = km.layers.first() else {
        return vec![];
    };
    base.bindings
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            b.behavior == "mt" && matches!(b.hold(), Some("LSHFT" | "RSHFT" | "LSHIFT" | "RSHIFT"))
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
        .find(|cb| cb.binding.behavior == "kp" && binding_char(&cb.binding) == Some(c))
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
            .position(|b| binding_char(b) == Some(target))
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
            .filter_map(binding_char)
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
        .position(|b| binding_char(b) == Some(target) || binding_char(b) == Some(c))
}

/// Every typeable character on a layer with its position.
pub fn typeable_on_layer(km: &Keymap, layer: usize) -> HashMap<usize, char> {
    km.layers
        .get(layer)
        .map(|l| {
            l.bindings
                .iter()
                .enumerate()
                .filter_map(|(i, b)| binding_char(b).map(|c| (i, c)))
                .collect()
        })
        .unwrap_or_default()
}
