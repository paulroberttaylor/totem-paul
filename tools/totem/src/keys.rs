//! Key and binding helpers shared by several commands: canonical forms for
//! comparison, short labels for drawing, and Totem position descriptions.

use zmk_keymap::{Action, Binding, Keymap, behavior_label, keycode_char};
use zmk_layout::{Hand, PhysicalLayout};
use zmk_studio::keycode_to_usage;

/// Rows of the Totem keymap (3 x 5+5 with outer pinkies on the third row, then thumbs).
pub const TOTEM_ROWS: [usize; 4] = [10, 10, 12, 6];
pub const TOTEM_KEYS: usize = 38;

/// Canonical form of a keycode expression: aliases (`LCTL`/`LCTRL`, `RET`/`ENTER`,
/// `LS(N7)`/`AMPS`) all map to the same HID usage value.
pub fn canon_keycode(code: &str) -> String {
    match keycode_to_usage(code) {
        Some(u) => format!("{u:08X}"),
        None => code.trim().to_uppercase(),
    }
}

/// Canonical mouse button name for `&mkp` parameters.
pub fn canon_mouse_button(p: &str) -> String {
    match p.trim().to_uppercase().as_str() {
        "LCLK" | "MB1" => "MB1".into(),
        "RCLK" | "MB2" => "MB2".into(),
        "MCLK" | "MB3" => "MB3".into(),
        "MB4" => "MB4".into(),
        "MB5" => "MB5".into(),
        other => other.to_string(),
    }
}

fn canon_layer(km: &Keymap, p: &str) -> String {
    match km.resolve_layer(p) {
        Some(i) => format!("layer{i}"),
        None => p.trim().to_string(),
    }
}

/// Canonical string for a binding, so file and keyboard spellings compare equal.
pub fn canon_binding(b: &Binding, km: &Keymap) -> String {
    let params: Vec<String> = match (b.behavior.as_str(), b.params.as_slice()) {
        ("kp", [k]) => vec![canon_keycode(k)],
        ("mt", [h, t]) => vec![canon_keycode(h), canon_keycode(t)],
        ("lt", [l, t]) => vec![canon_layer(km, l), canon_keycode(t)],
        ("tog" | "mo" | "to", [l]) => vec![canon_layer(km, l)],
        ("mkp", [m]) => vec![canon_mouse_button(m)],
        (name, [hold, tap]) if km.hold_tap(name).is_some() => {
            let ht = km.hold_tap(name).expect("checked");
            let half = |behavior: &str, p: &str| match behavior {
                "kp" => canon_keycode(p),
                "mo" | "tog" | "to" | "lt" => canon_layer(km, p),
                // Zero-parameter behaviour (macro): the parameter is ignored.
                _ => "_".to_string(),
            };
            vec![half(&ht.hold_behavior, hold), half(&ht.tap_behavior, tap)]
        }
        _ => b.params.iter().map(|p| p.trim().to_string()).collect(),
    };
    format!("&{} {}", b.behavior, params.join(" "))
        .trim_end()
        .to_string()
}

/// Mac symbol for a modifier keycode, if it is one.
pub fn mod_symbol(code: &str) -> Option<&'static str> {
    match canon_keycode(code).as_str() {
        c if c == canon_keycode("LCTRL") || c == canon_keycode("RCTRL") => Some("⌃"),
        c if c == canon_keycode("LSHFT") || c == canon_keycode("RSHFT") => Some("⇧"),
        c if c == canon_keycode("LALT") || c == canon_keycode("RALT") => Some("⌥"),
        c if c == canon_keycode("LGUI") || c == canon_keycode("RGUI") => Some("⌘"),
        _ => None,
    }
}

fn wrapper_symbol(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "LC" | "RC" => "⌃",
        "LS" | "RS" => "⇧",
        "LA" | "RA" => "⌥",
        "LG" | "RG" => "⌘",
        _ => return None,
    })
}

/// Short human-readable label for a keycode expression such as `A`, `SEMI`, `LA(N3)`.
pub fn key_label(code: &str) -> String {
    let code = code.trim();
    if let Some(open) = code.find('(')
        && let Some(inner) = code[open + 1..].strip_suffix(')')
        && let Some(sym) = wrapper_symbol(&code[..open])
    {
        return format!("{sym}{}", key_label(inner));
    }
    if let Some(s) = mod_symbol(code) {
        return s.to_string();
    }
    let named = match code {
        "ESC" | "ESCAPE" => "Esc",
        "TAB" => "Tab",
        "RET" | "ENTER" | "RETURN" => "Ent",
        "SPACE" => "Spc",
        "BSPC" | "BACKSPACE" => "Bspc",
        "DEL" | "DELETE" => "Del",
        "HOME" => "Home",
        "END" => "End",
        "PG_UP" | "PAGE_UP" => "PgUp",
        "PG_DN" | "PAGE_DOWN" => "PgDn",
        "UP" | "UP_ARROW" => "↑",
        "DOWN" | "DOWN_ARROW" => "↓",
        "LEFT" | "LEFT_ARROW" => "←",
        "RIGHT" | "RIGHT_ARROW" => "→",
        "CAPS" | "CAPSLOCK" => "Caps",
        "LANG1" => "かな",
        "LANG2" => "英数",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    if let Some(c) = keycode_char(code) {
        return c.to_ascii_uppercase().to_string();
    }
    code.to_string()
}

fn mouse_label(p: &str) -> String {
    match canon_mouse_button(p).as_str() {
        "MB1" => "LClk".into(),
        "MB2" => "RClk".into(),
        "MB3" => "MClk".into(),
        "MB4" => "MB4".into(),
        "MB5" => "MB5".into(),
        o => o.to_string(),
    }
}

fn direction_label(p: &str, prefix: &str, left: &str, right: &str, up: &str, down: &str) -> String {
    let arrow = if p.ends_with("LEFT") {
        left
    } else if p.ends_with("RIGHT") {
        right
    } else if p.ends_with("UP") {
        up
    } else if p.ends_with("DOWN") || p.ends_with("DN") {
        down
    } else {
        return p.to_string();
    };
    format!("{prefix}{arrow}")
}

/// Layer display name for a layer parameter (`NUM`, `2`).
pub fn layer_name(km: &Keymap, param: &str) -> String {
    match km.resolve_layer(param) {
        Some(i) => {
            let l = &km.layers[i];
            l.name.clone().unwrap_or_else(|| l.node.clone())
        }
        None => param.to_string(),
    }
}

/// What a key shows when drawn: the tap label and an optional hold label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyLabel {
    pub tap: String,
    pub hold: String,
}

fn kl(tap: impl Into<String>, hold: impl Into<String>) -> KeyLabel {
    KeyLabel {
        tap: tap.into(),
        hold: hold.into(),
    }
}

fn action_label(a: &Action, km: &Keymap) -> String {
    match a {
        Action::Key(k) | Action::Modifier(k) => key_label(k),
        Action::Layer(l) => layer_name(km, l),
        Action::Behavior(n) => {
            binding_label(
                &Binding {
                    behavior: n.clone(),
                    params: vec![],
                },
                km,
            )
            .tap
        }
    }
}

pub fn binding_label(b: &Binding, km: &Keymap) -> KeyLabel {
    if km.hold_tap(&b.behavior).is_some()
        && let (Some(tap), Some(hold)) = (km.tap_of(b), km.hold_of(b))
    {
        return kl(action_label(&tap, km), action_label(&hold, km));
    }
    if let Some(text) = behavior_label(b) {
        return kl(text, "");
    }
    match (b.behavior.as_str(), b.params.as_slice()) {
        ("trans", _) => kl("▽", ""),
        ("none", _) => kl("∅", ""),
        ("kp", [k]) => kl(key_label(k), ""),
        ("mt", [h, t]) => kl(key_label(t), key_label(h)),
        ("lt", [l, t]) => kl(key_label(t), layer_name(km, l)),
        ("mkp", [m]) => kl(mouse_label(m), ""),
        ("mmv", [d]) => kl(direction_label(d, "Ms", "←", "→", "↑", "↓"), ""),
        ("msc", [d]) => kl(direction_label(d, "Sc", "←", "→", "↑", "↓"), ""),
        ("studio_unlock", _) => kl("Unlock", ""),
        ("tog", [l]) => kl(format!("→{}", layer_name(km, l)), ""),
        ("mo", [l]) => kl("mo", layer_name(km, l)),
        ("to", [l]) => kl("to", layer_name(km, l)),
        ("bootloader", _) => kl("Boot", ""),
        ("sys_reset", _) => kl("Reset", ""),
        ("bt", ps) => kl("BT", ps.join(" ").replace("BT_", "")),
        ("out", ps) => kl("Out", ps.join(" ").replace("OUT_", "")),
        ("tmux_prefix", _) => kl("TMUX", ""),
        ("pound", _) => kl("£", ""),
        (name, _) => kl(name.to_uppercase(), ""),
    }
}

/// Single-line description of a binding for combo lists and tables.
pub fn binding_short(b: &Binding, km: &Keymap) -> String {
    let l = binding_label(b, km);
    if l.hold.is_empty() {
        l.tap
    } else if km.is_hold_tap(b) {
        format!("{} (hold {})", l.tap, l.hold)
    } else {
        format!("{} {}", l.tap, l.hold)
    }
}

/// (row, col), both zero-based, of a keymap position on the Totem.
pub fn row_col(pos: usize) -> Option<(usize, usize)> {
    let mut start = 0;
    for (r, len) in TOTEM_ROWS.iter().enumerate() {
        if pos < start + len {
            return Some((r, pos - start));
        }
        start += len;
    }
    None
}

/// `left, row 2 col 4` (one-based) for a position.
pub fn pos_desc(layout: Option<&PhysicalLayout>, pos: usize) -> String {
    let hand = layout.and_then(|l| l.hand(pos)).map(|h| match h {
        Hand::Left => "left",
        Hand::Right => "right",
    });
    let rc = row_col(pos).map(|(r, c)| format!("row {} col {}", r + 1, c + 1));
    match (hand, rc) {
        (Some(h), Some(rc)) => format!("{h}, {rc}"),
        (None, Some(rc)) => rc,
        _ => format!("pos {pos}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(s: &str) -> Binding {
        Binding::parse(s).unwrap()
    }

    #[test]
    fn canon_aliases() {
        assert_eq!(canon_keycode("LCTL"), canon_keycode("LCTRL"));
        assert_eq!(canon_keycode("ENTER"), canon_keycode("RET"));
        assert_eq!(canon_keycode("LS(LA(X))"), canon_keycode("LA(LS(X))"));
        assert_ne!(canon_keycode("A"), canon_keycode("B"));
        assert_eq!(canon_keycode("NOT_A_KEY"), "NOT_A_KEY");
        assert_eq!(canon_mouse_button("LCLK"), canon_mouse_button("MB1"));
    }

    #[test]
    fn labels() {
        let km = Keymap {
            defines: [("NUM".to_string(), "1".to_string())].into(),
            layers: vec![
                zmk_keymap::Layer {
                    node: "base_layer".into(),
                    name: Some("BASE".into()),
                    bindings: vec![],
                },
                zmk_keymap::Layer {
                    node: "num_layer".into(),
                    name: Some("NUM".into()),
                    bindings: vec![],
                },
            ],
            combos: vec![],
            macros: vec![],
            hold_taps: vec![zmk_keymap::HoldTap {
                label: "hml".into(),
                node: "home_row_mod_left".into(),
                display_name: None,
                hold_behavior: "kp".into(),
                tap_behavior: "kp".into(),
            }],
            conditional_layers: vec![],
        };
        assert_eq!(binding_label(&b("&kp N1"), &km), kl("1", ""));
        assert_eq!(binding_label(&b("&kp SEMI"), &km), kl(";", ""));
        assert_eq!(binding_label(&b("&kp Q"), &km), kl("Q", ""));
        assert_eq!(binding_label(&b("&mt LALT A"), &km), kl("A", "⌥"));
        assert_eq!(binding_label(&b("&mt LGUI S"), &km), kl("S", "⌘"));
        assert_eq!(binding_label(&b("&mt LCTRL R"), &km), kl("R", "⌃"));
        assert_eq!(binding_label(&b("&mt RSHFT N"), &km), kl("N", "⇧"));
        assert_eq!(binding_label(&b("&lt NUM DEL"), &km), kl("Del", "NUM"));
        assert_eq!(binding_label(&b("&hml LALT A"), &km), kl("A", "⌥"));
        assert_eq!(binding_label(&b("&hml LSHFT T"), &km), kl("T", "⇧"));
        assert_eq!(binding_label(&b("&tog NUM"), &km), kl("→NUM", ""));
        assert_eq!(binding_label(&b("&kp LANG2"), &km), kl("英数", ""));
        assert_eq!(binding_label(&b("&kp LANG1"), &km), kl("かな", ""));
        assert_eq!(binding_label(&b("&tmx Z"), &km), kl("zoom", ""));
        assert_eq!(binding_label(&b("&ldr2 B D"), &km), kl("␣bd", ""));
        assert_eq!(binding_label(&b("&bt BT_SEL 2"), &km), kl("BT 2", ""));
        assert_eq!(binding_label(&b("&bt BT_CLR"), &km), kl("BTclr", ""));
        assert_eq!(binding_label(&b("&out OUT_TOG"), &km), kl("Out", ""));
        assert_eq!(binding_label(&b("&caps_word"), &km), kl("CapsW", ""));
        assert_eq!(binding_label(&b("&dictate"), &km), kl("Dict", ""));
        assert_eq!(
            binding_short(&b("&hml LALT A"), &km),
            "A (hold ⌥)".to_string()
        );
        assert_eq!(
            canon_binding(&b("&hml LCTL A"), &km),
            canon_binding(&b("&hml LCTRL A"), &km)
        );
        assert_eq!(binding_label(&b("&trans"), &km), kl("▽", ""));
        assert_eq!(binding_label(&b("&mkp LCLK"), &km), kl("LClk", ""));
        assert_eq!(binding_label(&b("&mmv MOVE_LEFT"), &km), kl("Ms←", ""));
        assert_eq!(binding_label(&b("&msc SCRL_DOWN"), &km), kl("Sc↓", ""));
        assert_eq!(binding_label(&b("&studio_unlock"), &km), kl("Unlock", ""));
        assert_eq!(binding_label(&b("&tmux_prefix"), &km), kl("TMUX", ""));
        assert_eq!(binding_label(&b("&pound"), &km), kl("£", ""));
        assert_eq!(binding_label(&b("&kp LA(N3)"), &km), kl("⌥3", ""));
        assert_eq!(binding_label(&b("&kp PG_DN"), &km), kl("PgDn", ""));
    }

    #[test]
    fn positions() {
        assert_eq!(row_col(0), Some((0, 0)));
        assert_eq!(row_col(10), Some((1, 0)));
        assert_eq!(row_col(20), Some((2, 0)));
        assert_eq!(row_col(37), Some((3, 5)));
        assert_eq!(row_col(38), None);
        assert_eq!(pos_desc(None, 11), "row 2 col 2");
    }
}
