//! Short key-cap labels for bindings: a tap label and an optional hold label.

use crate::keyinfo::layer_name;
use zmk_keymap::{Action, Binding, Keymap, behavior_label, keycode_char};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

/// macOS symbol for a modifier keycode.
pub fn mod_symbol(code: &str) -> Option<&'static str> {
    Some(match code {
        "LCTRL" | "LCTL" | "RCTRL" | "RCTL" | "LCONTROL" | "RCONTROL" => "⌃",
        "LSHFT" | "LSHIFT" | "RSHFT" | "RSHIFT" => "⇧",
        "LALT" | "RALT" | "LOPT" | "ROPT" => "⌥",
        "LGUI" | "RGUI" | "LCMD" | "RCMD" | "LWIN" | "RWIN" => "⌘",
        _ => return None,
    })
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

/// Label for a keycode expression such as `A`, `SEMI`, `LA(N3)`.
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
        return c.to_string();
    }
    code.to_string()
}

fn mouse_label(p: &str) -> String {
    match p.to_uppercase().as_str() {
        "LCLK" | "MB1" => "LClk".into(),
        "RCLK" | "MB2" => "RClk".into(),
        "MCLK" | "MB3" => "MClk".into(),
        o => o.to_string(),
    }
}

fn direction_label(p: &str, prefix: &str) -> String {
    let arrow = if p.ends_with("LEFT") {
        "←"
    } else if p.ends_with("RIGHT") {
        "→"
    } else if p.ends_with("UP") {
        "↑"
    } else if p.ends_with("DOWN") || p.ends_with("DN") {
        "↓"
    } else {
        return p.to_string();
    };
    format!("{prefix}{arrow}")
}

fn layer_param(km: &Keymap, param: &str) -> String {
    match km.resolve_layer(param) {
        Some(i) => layer_name(km, i),
        None => param.to_string(),
    }
}

fn action_label(a: &Action, km: &Keymap) -> String {
    match a {
        Action::Key(k) | Action::Modifier(k) => key_label(k),
        Action::Layer(l) => layer_param(km, l),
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
        ("lt", [l, t]) => kl(key_label(t), layer_param(km, l)),
        ("mkp", [m]) => kl(mouse_label(m), ""),
        ("mmv", [d]) => kl(direction_label(d, "Ms"), ""),
        ("msc", [d]) => kl(direction_label(d, "Sc"), ""),
        ("studio_unlock", _) => kl("Unlk", ""),
        ("tog", [l]) => kl(format!("→{}", layer_param(km, l)), ""),
        ("mo", [l]) => kl("mo", layer_param(km, l)),
        ("to", [l]) => kl("to", layer_param(km, l)),
        ("bootloader", _) => kl("Boot", ""),
        ("sys_reset", _) => kl("Reset", ""),
        ("bt", ps) => kl("BT", ps.join(" ").replace("BT_", "")),
        ("out", ps) => kl("Out", ps.join(" ").replace("OUT_", "")),
        ("tmux_prefix", _) => kl("TMUX", ""),
        ("pound", _) => kl("£", ""),
        (name, _) => kl(name.to_uppercase(), ""),
    }
}
