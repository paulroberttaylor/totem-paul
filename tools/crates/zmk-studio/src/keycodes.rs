//! ZMK keycode <-> HID usage parameter conversion.
//!
//! A `&kp` binding parameter is a 32-bit value: bits 0-15 usage id, bits 16-23 usage page
//! (0 is treated as the keyboard page 0x07 for legacy values), bits 24-31 implicit modifiers
//! (`app/include/dt-bindings/zmk/modifiers.h`: LCTL=0x01, LSFT=0x02, LALT=0x04, LGUI=0x08,
//! RCTL=0x10, RSFT=0x20, RALT=0x40, RGUI=0x80).

use crate::keycodes_table::{NAME_TO_USAGE, USAGE_TO_NAME};

const MODS: [(u32, &str); 8] = [
    (0x01, "LC"),
    (0x02, "LS"),
    (0x04, "LA"),
    (0x08, "LG"),
    (0x10, "RC"),
    (0x20, "RS"),
    (0x40, "RA"),
    (0x80, "RG"),
];

fn lookup_usage(usage: u32) -> Option<&'static str> {
    USAGE_TO_NAME
        .binary_search_by_key(&usage, |e| e.0)
        .ok()
        .map(|i| USAGE_TO_NAME[i].1)
}

fn lookup_name(name: &str) -> Option<u32> {
    NAME_TO_USAGE
        .binary_search_by_key(&name, |e| e.0)
        .ok()
        .map(|i| NAME_TO_USAGE[i].1)
}

/// Decode a key-press parameter into a ZMK keycode expression such as `A`, `SEMI`, `LC(B)`.
/// Returns `None` if the base usage has no name in ZMK's `keys.h`.
pub fn usage_to_keycode(param: u32) -> Option<String> {
    if let Some(n) = lookup_usage(param) {
        return Some(n.to_string());
    }
    let mods = param >> 24;
    let mut base = param & 0x00FF_FFFF;
    if base != 0 && base >> 16 == 0 {
        base |= 0x07 << 16; // legacy page-less keyboard usage
    }
    let mut s = lookup_usage(base)?.to_string();
    for (bit, name) in MODS.iter().rev() {
        if mods & bit != 0 {
            s = format!("{name}({s})");
        }
    }
    Some(s)
}

/// Inverse of [`usage_to_keycode`]: parse `A`, `LC(B)`, `LA(N3)`, `LC(LS(TAB))` ... into a parameter.
pub fn keycode_to_usage(name: &str) -> Option<u32> {
    let name = name.trim();
    if let Some(open) = name.find('(') {
        let inner = name[open + 1..].strip_suffix(')')?;
        let bit = MODS.iter().find(|(_, n)| *n == &name[..open])?.0;
        let v = keycode_to_usage(inner)?;
        return Some(v | (bit << 24));
    }
    lookup_name(name)
}
