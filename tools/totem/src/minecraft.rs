//! `totem check minecraft`: are Minecraft's key binds reachable on a keymap layer?

use crate::keys::{binding_label, canon_keycode, canon_mouse_button, pos_desc};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use zmk_keymap::{Binding, Keymap};
use zmk_layout::PhysicalLayout;

/// Actions that must be `ok` for the check to pass.
pub const CORE: [&str; 10] = [
    "forward",
    "left",
    "back",
    "right",
    "jump",
    "sneak",
    "sprint",
    "attack",
    "use",
    "inventory",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Key(String),
    Mouse(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mc {
    Unbound,
    Unmappable(String),
    Mapped { name: String, target: Target },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    pub action: String,
    pub key: String,
}

/// Parse `key_key.<action>:<key>` lines (everything else is ignored).
pub fn parse_options(text: &str) -> Vec<Bind> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("key_key.")?;
            let (action, key) = rest.split_once(':')?;
            Some(Bind {
                action: action.to_string(),
                key: key.trim().to_string(),
            })
        })
        .collect()
}

/// Map a Minecraft key name such as `key.keyboard.left.shift` to a ZMK keycode.
pub fn map_key(mc: &str) -> Mc {
    if mc == "key.keyboard.unknown" || mc.is_empty() {
        return Mc::Unbound;
    }
    if let Some(m) = mc.strip_prefix("key.mouse.") {
        let b = match m {
            "left" => "LCLK",
            "right" => "RCLK",
            "middle" => "MCLK",
            "4" => "MB4",
            "5" => "MB5",
            _ => return Mc::Unmappable(mc.to_string()),
        };
        return Mc::Mapped {
            name: b.to_string(),
            target: Target::Mouse(canon_mouse_button(b)),
        };
    }
    let Some(k) = mc.strip_prefix("key.keyboard.") else {
        return Mc::Unmappable(mc.to_string());
    };
    let code: String = match k {
        "space" => "SPACE".into(),
        "left.shift" => "LSHFT".into(),
        "right.shift" => "RSHFT".into(),
        "left.control" => "LCTRL".into(),
        "right.control" => "RCTRL".into(),
        "left.alt" => "LALT".into(),
        "right.alt" => "RALT".into(),
        "left.win" => "LGUI".into(),
        "right.win" => "RGUI".into(),
        "tab" => "TAB".into(),
        "escape" => "ESC".into(),
        "enter" => "RET".into(),
        "backspace" => "BSPC".into(),
        "delete" => "DEL".into(),
        "insert" => "INS".into(),
        "home" => "HOME".into(),
        "end" => "END".into(),
        "page.up" => "PG_UP".into(),
        "page.down" => "PG_DN".into(),
        "up" => "UP".into(),
        "down" => "DOWN".into(),
        "left" => "LEFT".into(),
        "right" => "RIGHT".into(),
        "slash" => "FSLH".into(),
        "backslash" => "BSLH".into(),
        "grave.accent" => "GRAVE".into(),
        "minus" => "MINUS".into(),
        "equal" => "EQUAL".into(),
        "comma" => "COMMA".into(),
        "period" => "DOT".into(),
        "semicolon" => "SEMI".into(),
        "apostrophe" => "SQT".into(),
        "left.bracket" => "LBKT".into(),
        "right.bracket" => "RBKT".into(),
        "caps.lock" => "CAPS".into(),
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_lowercase() => s.to_uppercase(),
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => format!("N{s}"),
        s if s.starts_with('f') && s[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => {
            s.to_uppercase()
        }
        _ => return Mc::Unmappable(mc.to_string()),
    };
    Mc::Mapped {
        target: Target::Key(canon_keycode(&code)),
        name: code,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ok,
    HoldTap,
    Combo,
    OtherLayer,
    Missing,
    Unbound,
    Unmappable,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::HoldTap => "hold-tap",
            Status::Combo => "combo",
            Status::OtherLayer => "other-layer",
            Status::Missing => "missing",
            Status::Unbound => "unbound",
            Status::Unmappable => "unmappable",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub action: String,
    pub minecraft_key: String,
    pub zmk: Option<String>,
    pub status: Status,
    pub core: bool,
    pub whence: String,
}

/// Binding in effect at `pos` when `layer` is the top layer: `&trans` falls through to BASE.
pub fn effective(km: &Keymap, layer: usize, pos: usize) -> Option<&Binding> {
    let b = km.layers.get(layer)?.bindings.get(pos)?;
    if b.is_transparent() && layer != 0 {
        return km.layers.first()?.bindings.get(pos);
    }
    Some(b)
}

pub fn combo_positions_on(km: &Keymap, layer: usize) -> Vec<usize> {
    let mut v: Vec<usize> = km
        .combos
        .iter()
        .filter(|c| match &c.layers {
            None => true,
            Some(ls) => ls.iter().any(|t| km.resolve_layer(t) == Some(layer)),
        })
        .flat_map(|c| c.key_positions.iter().copied())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    TapOf,
    HoldOf,
}

fn matches_target(km: &Keymap, b: &Binding, t: &Target) -> Option<Kind> {
    match t {
        Target::Mouse(m) => (b.behavior == "mkp" && b.params.len() == 1)
            .then(|| canon_mouse_button(&b.params[0]) == *m)
            .filter(|x| *x)
            .map(|_| Kind::Plain),
        Target::Key(want) => {
            if let ("kp", [k]) = (b.behavior.as_str(), b.params.as_slice()) {
                return (canon_keycode(k) == *want).then_some(Kind::Plain);
            }
            // Hold-taps: built-in `mt`/`lt` and custom ones such as `hml`/`hmr`.
            if !km.is_hold_tap(b) {
                return None;
            }
            if km
                .tap_of(b)
                .and_then(|a| a.key().map(canon_keycode))
                .is_some_and(|k| k == *want)
            {
                return Some(Kind::TapOf);
            }
            km.hold_of(b)
                .and_then(|a| a.key().map(canon_keycode))
                .is_some_and(|k| k == *want)
                .then_some(Kind::HoldOf)
        }
    }
}

fn find_on_layer(km: &Keymap, layer: usize, t: &Target) -> Vec<(usize, Kind)> {
    let n = km.layers.get(layer).map_or(0, |l| l.bindings.len());
    (0..n)
        .filter_map(|p| {
            let b = effective(km, layer, p)?;
            matches_target(km, b, t).map(|k| (p, k))
        })
        .collect()
}

fn where_text(
    km: &Keymap,
    layout: Option<&PhysicalLayout>,
    layer: usize,
    hits: &[(usize, Kind)],
) -> String {
    hits.iter()
        .take(3)
        .map(|&(p, kind)| {
            let b = effective(km, layer, p).expect("hit position has a binding");
            let base = km
                .layers
                .first()
                .and_then(|l| l.bindings.get(p))
                .map(|b| binding_label(b, km).tap)
                .unwrap_or_default();
            let how = match kind {
                Kind::Plain => String::new(),
                Kind::TapOf => format!(" tap of {}", b.to_zmk()),
                Kind::HoldOf => format!(" hold of {}", b.to_zmk()),
            };
            format!("{} [BASE: {base}]{how}", pos_desc(layout, p))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Classify one mapped target on a layer.
pub fn classify(
    km: &Keymap,
    layout: Option<&PhysicalLayout>,
    layer: usize,
    t: &Target,
) -> (Status, String) {
    let combos = combo_positions_on(km, layer);
    let hits = find_on_layer(km, layer, t);
    let plain: Vec<_> = hits
        .iter()
        .copied()
        .filter(|h| h.1 == Kind::Plain)
        .collect();
    let free: Vec<_> = plain
        .iter()
        .copied()
        .filter(|h| !combos.contains(&h.0))
        .collect();
    if !free.is_empty() {
        return (Status::Ok, where_text(km, layout, layer, &free));
    }
    if !plain.is_empty() {
        let mut text = where_text(km, layout, layer, &plain);
        let names: Vec<_> = km
            .combos
            .iter()
            .filter(|c| plain.iter().any(|h| c.key_positions.contains(&h.0)))
            .map(|c| format!("{} ({} ms)", c.name, c.timeout_ms.unwrap_or(50)))
            .collect();
        text.push_str(&format!("; in combo {}", names.join(", ")));
        return (Status::Combo, text);
    }
    if !hits.is_empty() {
        return (Status::HoldTap, where_text(km, layout, layer, &hits));
    }
    for other in 0..km.layers.len() {
        if other == layer {
            continue;
        }
        let h = find_on_layer(km, other, t);
        let plain: Vec<_> = h.iter().copied().filter(|x| x.1 == Kind::Plain).collect();
        let use_hits = if plain.is_empty() { &h } else { &plain };
        if !use_hits.is_empty() {
            let lname = crate::show::layer_title(&km.layers[other]);
            return (
                Status::OtherLayer,
                format!("{lname}: {}", where_text(km, layout, other, use_hits)),
            );
        }
    }
    (Status::Missing, "not on the keyboard".into())
}

/// Check every bound action in `binds` against `layer`.
pub fn check(
    km: &Keymap,
    layout: Option<&PhysicalLayout>,
    layer: usize,
    binds: &[Bind],
) -> Vec<Row> {
    let mut rows: Vec<Row> = binds
        .iter()
        .filter(|b| !b.action.starts_with("debug."))
        .map(|b| {
            let core = CORE.contains(&b.action.as_str());
            let (status, zmk, whence) = match map_key(&b.key) {
                Mc::Unbound => (Status::Unbound, None, String::new()),
                Mc::Unmappable(k) => (
                    Status::Unmappable,
                    None,
                    format!("no ZMK equivalent known for {k}"),
                ),
                Mc::Mapped { name, target } => {
                    let (s, w) = classify(km, layout, layer, &target);
                    (s, Some(name), w)
                }
            };
            Row {
                action: b.action.clone(),
                minecraft_key: b.key.clone(),
                zmk,
                status,
                core,
                whence,
            }
        })
        .collect();
    // Core actions first (in CORE order), then the rest in file order.
    rows.sort_by_key(|r| {
        CORE.iter()
            .position(|c| *c == r.action)
            .unwrap_or(CORE.len())
    });
    rows
}

pub fn core_failures(rows: &[Row]) -> Vec<&Row> {
    rows.iter()
        .filter(|r| r.core && !matches!(r.status, Status::Ok | Status::Unbound))
        .collect()
}

pub fn render_table(rows: &[Row]) -> String {
    let shown: Vec<&Row> = rows
        .iter()
        .filter(|r| r.status != Status::Unbound)
        .collect();
    let aw = shown
        .iter()
        .map(|r| r.action.len())
        .max()
        .unwrap_or(6)
        .max(6);
    let kw = shown
        .iter()
        .map(|r| r.minecraft_key.trim_start_matches("key.").len())
        .max()
        .unwrap_or(9)
        .max(9);
    let mut out = format!(
        "{:<aw$}  {:<kw$}  {:<11}  Where\n",
        "Action", "Minecraft", "Status"
    );
    for r in shown {
        let star = if r.core { "*" } else { " " };
        out.push_str(&format!(
            "{:<aw$}{star} {:<kw$}  {:<11}  {}\n",
            r.action,
            r.minecraft_key.trim_start_matches("key."),
            r.status.as_str(),
            r.whence
        ));
    }
    out
}

pub fn summary(rows: &[Row]) -> String {
    let count = |s: Status| rows.iter().filter(|r| r.status == s).count();
    format!(
        "{} ok, {} hold-tap, {} combo, {} other-layer, {} missing ({} unbound, {} unmappable not counted)",
        count(Status::Ok),
        count(Status::HoldTap),
        count(Status::Combo),
        count(Status::OtherLayer),
        count(Status::Missing),
        count(Status::Unbound),
        count(Status::Unmappable),
    )
}

// ---------- files ----------

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

pub fn default_options(home: &Path) -> PathBuf {
    home.join("Library/Application Support/minecraft/options.txt")
}

pub fn instances_dir(home: &Path) -> PathBuf {
    home.join("Documents/curseforge/minecraft/Instances")
}

pub fn instance_options(home: &Path, name: &str) -> PathBuf {
    instances_dir(home).join(name).join("options.txt")
}

/// `(name, options.txt path)` of every CurseForge instance that has an options file.
pub fn list_instances(home: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(instances_dir(home)) else {
        return Vec::new();
    };
    let mut v: Vec<(String, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path().join("options.txt");
            p.is_file()
                .then(|| (e.file_name().to_string_lossy().into_owned(), p))
        })
        .collect();
    v.sort();
    v
}

pub struct Args {
    pub options: Option<PathBuf>,
    pub instance: Option<String>,
    pub list: bool,
    pub layer: Option<String>,
    pub json: bool,
}

/// Run the command; returns the process exit code.
pub fn run(repo: &Path, a: &Args) -> Result<i32> {
    let home = home()?;
    if a.list {
        println!("vanilla: {}", default_options(&home).display());
        for (n, p) in list_instances(&home) {
            println!("{n}: {}", p.display());
        }
        return Ok(0);
    }
    let path = match (&a.options, &a.instance) {
        (Some(p), _) => p.clone(),
        (None, Some(n)) => instance_options(&home, n),
        _ => default_options(&home),
    };
    let text = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "cannot read {} (use --list to see instances)",
            path.display()
        )
    })?;
    let km = crate::repo::load_keymap(repo)?;
    let layout = crate::repo::load_layout(repo).ok();
    let (layer, note) = match &a.layer {
        Some(n) => match km.layer_index(n) {
            Some(i) => (i, None),
            None => bail!("no layer named {n:?} in the keymap"),
        },
        None => match km.layer_index("GAME") {
            Some(i) => (i, None),
            None => (
                0,
                Some("note: the keymap has no GAME layer yet, so this checks BASE"),
            ),
        },
    };
    let binds = parse_options(&text);
    let rows = check(&km, layout.as_ref(), layer, &binds);
    let failures = core_failures(&rows);
    let code = i32::from(!failures.is_empty());
    if a.json {
        let v = serde_json::json!({
            "options": path.display().to_string(),
            "layer": crate::show::layer_title(&km.layers[layer]),
            "rows": rows,
            "core_ok": failures.is_empty(),
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(code);
    }
    println!("Options: {}", path.display());
    println!("Layer:   {}", crate::show::layer_title(&km.layers[layer]));
    if let Some(n) = note {
        println!("{n}");
    }
    println!();
    print!("{}", render_table(&rows));
    println!("\n* = core movement/combat action");
    println!("{}", summary(&rows));
    if failures.is_empty() {
        println!("Core actions: all ok");
    } else {
        let names: Vec<_> = failures.iter().map(|r| r.action.as_str()).collect();
        println!("Core actions NOT ok: {}", names.join(", "));
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{load_keymap, load_layout, test_repo};

    const VANILLA: &str = "\
version:4440
key_key.attack:key.mouse.left
key_key.use:key.mouse.right
key_key.forward:key.keyboard.w
key_key.left:key.keyboard.a
key_key.back:key.keyboard.s
key_key.right:key.keyboard.d
key_key.jump:key.keyboard.space
key_key.sneak:key.keyboard.left.shift
key_key.sprint:key.keyboard.left.control
key_key.inventory:key.keyboard.e
key_key.command:key.keyboard.slash
key_key.hotbar.1:key.keyboard.1
key_key.smoothCamera:key.keyboard.unknown
key_key.debug.reloadChunk:key.keyboard.a
";

    fn rows_for(km: &Keymap, layer: usize) -> Vec<Row> {
        let layout = load_layout(&test_repo()).unwrap();
        check(km, Some(&layout), layer, &parse_options(VANILLA))
    }

    fn status(rows: &[Row], action: &str) -> Status {
        rows.iter().find(|r| r.action == action).unwrap().status
    }

    #[test]
    fn parses_options() {
        let b = parse_options(VANILLA);
        assert!(
            b.iter()
                .any(|x| x.action == "forward" && x.key == "key.keyboard.w")
        );
        assert!(!b.iter().any(|x| x.action == "version"));
    }

    #[test]
    fn maps_keys() {
        assert_eq!(map_key("key.keyboard.unknown"), Mc::Unbound);
        let Mc::Mapped { name, .. } = map_key("key.keyboard.left.shift") else {
            panic!()
        };
        assert_eq!(name, "LSHFT");
        let Mc::Mapped { name, .. } = map_key("key.keyboard.1") else {
            panic!()
        };
        assert_eq!(name, "N1");
        let Mc::Mapped { name, .. } = map_key("key.keyboard.f11") else {
            panic!()
        };
        assert_eq!(name, "F11");
        assert!(matches!(map_key("key.keyboard.f13"), Mc::Unmappable(_)));
        assert!(matches!(
            map_key("key.mouse.middle"),
            Mc::Mapped {
                target: Target::Mouse(_),
                ..
            }
        ));
    }

    #[test]
    fn real_keymap_vanilla_on_base() {
        let km = load_keymap(&test_repo()).unwrap();
        let rows = rows_for(&km, 0);
        // BASE: forward is W (position 1), which is in the W+F backtick combo.
        assert_eq!(status(&rows, "forward"), Status::Combo);
        // A is the tap of a home-row mod.
        assert_eq!(status(&rows, "left"), Status::HoldTap);
        // S is a home-row mod tap too; D is a plain key in no combo.
        assert_eq!(status(&rows, "back"), Status::HoldTap);
        assert_eq!(status(&rows, "right"), Status::Ok);
        assert_eq!(status(&rows, "jump"), Status::Ok);
        assert_eq!(status(&rows, "inventory"), Status::HoldTap);
        // Shift only exists as holding a home-row mod.
        assert_eq!(status(&rows, "sneak"), Status::HoldTap);
        assert_eq!(status(&rows, "sprint"), Status::HoldTap);
        // Mouse buttons live on the MOUSE layer.
        assert_eq!(status(&rows, "attack"), Status::OtherLayer);
        assert!(
            rows.iter()
                .find(|r| r.action == "attack")
                .unwrap()
                .whence
                .contains("MOUSE")
        );
        assert_eq!(status(&rows, "smoothCamera"), Status::Unbound);
        assert!(!rows.iter().any(|r| r.action.starts_with("debug.")));
        assert!(!core_failures(&rows).is_empty());
    }

    #[test]
    fn real_game_layer_passes_via_run() {
        let dir = tempfile::tempdir().unwrap();
        let opts = dir.path().join("options.txt");
        std::fs::write(&opts, VANILLA).unwrap();
        let km = load_keymap(&test_repo()).unwrap();
        let game = km.layer_index("GAME").expect("keymap has a GAME layer");
        let rows = rows_for(&km, game);
        for r in rows.iter().filter(|r| r.core) {
            assert_eq!(r.status, Status::Ok, "{} -> {}", r.action, r.whence);
        }
        assert!(core_failures(&rows).is_empty());
        let code = run(
            &test_repo(),
            &Args {
                options: Some(opts),
                instance: None,
                list: false,
                layer: Some("GAME".into()),
                json: false,
            },
        )
        .unwrap();
        assert_eq!(code, 0);
    }

    #[test]
    fn real_base_home_row_keys_are_hold_taps() {
        let km = load_keymap(&test_repo()).unwrap();
        let rows = rows_for(&km, 0);
        // A / S / E are taps of &hml / &hmr; Shift and Ctrl exist only as holds.
        for action in ["left", "back", "inventory", "sneak", "sprint"] {
            assert_eq!(status(&rows, action), Status::HoldTap, "{action}");
        }
        let left = rows.iter().find(|r| r.action == "left").unwrap();
        assert!(
            left.whence.contains("tap of &hml LALT A"),
            "{}",
            left.whence
        );
        let sneak = rows.iter().find(|r| r.action == "sneak").unwrap();
        assert!(
            sneak.whence.contains("hold of &hml LSHFT T"),
            "{}",
            sneak.whence
        );
    }

    #[test]
    fn effective_falls_through_to_base() {
        let km = load_keymap(&test_repo()).unwrap();
        // NAV position 0 is &trans -> BASE &kp Q
        assert_eq!(effective(&km, 1, 0).unwrap().to_zmk(), "&kp Q");
        assert_eq!(effective(&km, 1, 16).unwrap().to_zmk(), "&kp LEFT");
    }

    #[test]
    fn combo_layers_resolution() {
        let km = load_keymap(&test_repo()).unwrap();
        let base = combo_positions_on(&km, 0);
        assert!(base.contains(&1) && base.contains(&2) && base.contains(&20));
        let nav = combo_positions_on(&km, 1);
        assert_eq!(nav, vec![20, 31]); // only the all-layer mouse combo
    }

    fn synthetic() -> Keymap {
        let mut src = String::from(
            "#define BASE 0\n#define GAME 1\n/ {\n keymap {\n compatible = \"zmk,keymap\";\n",
        );
        let base: Vec<String> = (0..38).map(|_| "&kp X".to_string()).collect();
        src.push_str(&format!(
            "base_layer {{ display-name = \"BASE\"; bindings = <{}>; }};\n",
            base.join(" ")
        ));
        // GAME: plain keys at the Minecraft positions, everything else transparent.
        let mut game: Vec<String> = (0..38).map(|_| "&trans".to_string()).collect();
        let set = [
            (1, "&kp W"),
            (10, "&kp A"),
            (11, "&kp S"),
            (12, "&kp D"),
            (32, "&kp SPACE"),
            (13, "&kp LSHFT"),
            (14, "&kp LCTRL"),
            (15, "&mkp LCLK"),
            (16, "&mkp RCLK"),
            (17, "&kp E"),
            (18, "&kp N1"),
        ];
        for (p, b) in set {
            game[p] = b.to_string();
        }
        src.push_str(&format!(
            "game_layer {{ display-name = \"GAME\"; bindings = <{}>; }};\n",
            game.join(" ")
        ));
        src.push_str(
            "};\n combos { compatible = \"zmk,combos\"; c1 { timeout-ms = <50>; key-positions = <1 2>; bindings = <&kp GRAVE>; layers = <BASE>; }; };\n};\n",
        );
        zmk_keymap::parse(&src).unwrap()
    }

    #[test]
    fn synthetic_game_layer_passes() {
        let km = synthetic();
        assert_eq!(km.layers.len(), 2);
        let rows = check(&km, None, 1, &parse_options(VANILLA));
        for r in rows.iter().filter(|r| r.core) {
            assert_eq!(r.status, Status::Ok, "{} -> {}", r.action, r.whence);
        }
        assert!(core_failures(&rows).is_empty());
        assert_eq!(status(&rows, "hotbar.1"), Status::Ok);
        // The BASE-only combo on W+F does not apply to GAME.
        let base_rows = check(&km, None, 0, &parse_options(VANILLA));
        assert_eq!(status(&base_rows, "forward"), Status::OtherLayer);
    }

    #[test]
    fn combo_applies_when_layers_unset() {
        let mut km = synthetic();
        km.combos[0].layers = None;
        let rows = check(&km, None, 1, &parse_options(VANILLA));
        assert_eq!(status(&rows, "forward"), Status::Combo);
        assert!(!core_failures(&rows).is_empty());
    }

    #[test]
    fn missing_when_not_anywhere() {
        let km = synthetic();
        let binds = parse_options("key_key.chat:key.keyboard.t\n");
        let rows = check(&km, None, 1, &binds);
        assert_eq!(status(&rows, "chat"), Status::Missing);
    }

    #[test]
    fn instances_listing() {
        let dir = tempfile::tempdir().unwrap();
        let inst = instances_dir(dir.path());
        std::fs::create_dir_all(inst.join("alpha")).unwrap();
        std::fs::create_dir_all(inst.join("empty")).unwrap();
        std::fs::write(inst.join("alpha/options.txt"), "x").unwrap();
        let l = list_instances(dir.path());
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, "alpha");
        assert_eq!(
            instance_options(dir.path(), "alpha"),
            inst.join("alpha/options.txt")
        );
    }

    #[test]
    fn table_renders() {
        let km = synthetic();
        let rows = check(&km, None, 1, &parse_options(VANILLA));
        let t = render_table(&rows);
        assert!(t.contains("forward") && t.contains("ok"));
        assert!(!t.contains("smoothCamera"));
        assert!(summary(&rows).contains("ok"));
    }
}
