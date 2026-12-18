use zmk_keymap::*;

fn src() -> String {
    let p = format!(
        "{}/../../../config/totem.keymap",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(p).unwrap()
}

fn km() -> Keymap {
    parse(&src()).unwrap()
}

#[test]
fn layers() {
    let k = km();
    let names: Vec<_> = k.layers.iter().map(|l| l.name.clone().unwrap()).collect();
    assert_eq!(
        names,
        [
            "BASE", "NAV", "NUM", "SYM", "MOUSE", "GAME", "TERM", "ADJUST"
        ]
    );
    for l in &k.layers {
        assert_eq!(l.bindings.len(), 38, "{}", l.node);
    }
    let base = k.layer("base").unwrap();
    assert_eq!(base.node, "base_layer");
    assert_eq!(base.bindings[10].to_zmk(), "&hml LALT A");
    assert_eq!(k.tap_of(&base.bindings[10]), Some(Action::Key("A".into())));
    assert_eq!(
        k.hold_of(&base.bindings[10]),
        Some(Action::Modifier("LALT".into()))
    );
    assert!(k.is_hold_tap(&base.bindings[10]));
    assert_eq!(base.bindings[37].to_zmk(), "&kp DEL");
    assert_eq!(k.hold_layer(&base.bindings[31]), Some(6));
    assert_eq!(k.resolve_layer("ADJ"), Some(7));
    assert_eq!(base.bindings[32].to_zmk(), "&lt NUM DEL");
    assert_eq!(k.resolve_layer("NUM"), Some(2));
    assert_eq!(k.resolve_layer("3"), Some(3));
    assert_eq!(k.layer_index("sym_layer"), Some(3));
    assert_eq!(
        k.layer("NUM").unwrap().bindings[0].behavior,
        "studio_unlock"
    );
    let sym = k.layer("SYM").unwrap();
    assert_eq!(sym.bindings[0].tap(), Some("AT"));
    assert_eq!(keycode_char("AT"), Some('@'));
    assert_eq!(keycode_char("A"), Some('a'));
    assert_eq!(keycode_char("N7"), Some('7'));
    assert_eq!(keycode_char("TAB"), None);
    assert!(k.layer("NAV").unwrap().bindings[0].is_transparent());
}

#[test]
fn combos_macros_defines() {
    let k = km();
    assert_eq!(k.combos.len(), 5);
    let names: Vec<_> = k.hold_taps.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(names, ["hml", "hmr", "tmux_term"]);
    assert_eq!(k.hold_tap("tmux_term").unwrap().hold_behavior, "mo");
    assert_eq!(k.hold_tap("tmux_term").unwrap().tap_behavior, "tmux_prefix");
    assert_eq!(k.conditional_requirements(7), Some(vec![1, 3]));
    let cells = |l: &str| {
        k.macros
            .iter()
            .find(|m| m.label == l)
            .unwrap()
            .binding_cells
    };
    assert_eq!(
        (cells("tmx"), cells("ldr"), cells("ldr2"), cells("dictate")),
        (1, 1, 2, 0)
    );
    let tilde = k.combos.iter().find(|c| c.name == "combo_tilde").unwrap();
    assert_eq!(tilde.key_positions, [2, 3]);
    assert_eq!(tilde.timeout_ms, Some(50));
    assert_eq!(tilde.layers, Some(vec!["BASE".to_string()]));
    let mouse = k.combos.iter().find(|c| c.name == "combo_mouse").unwrap();
    assert_eq!(mouse.key_positions, [20, 31]);
    assert_eq!(
        mouse.layers,
        Some(
            ["BASE", "NAV", "NUM", "SYM", "MOUSE"]
                .map(String::from)
                .to_vec()
        )
    );
    assert_eq!(mouse.binding.to_zmk(), "&tog MOUSE");
    let labels: Vec<_> = k.macros.iter().map(|m| m.label.as_str()).collect();
    assert!(labels.contains(&"tmux_prefix") && labels.contains(&"pound"));
    assert_eq!(k.macros[0].bindings_raw, "&macro_tap &kp LC(B)");
    assert_eq!(k.defines["BASE"], "0");
    assert_eq!(k.defines["MOUSE"], "4");
    assert_eq!(k.defines["ZMK_POINTING_DEFAULT_MOVE_VAL"], "1500");
}

#[test]
fn round_trip_identity() {
    let s = src();
    let k = parse(&s).unwrap();
    let sym = k.layer("SYM").unwrap();
    let out = replace_layer_bindings(&s, "SYM", &sym.bindings, &[10, 10, 12, 6]).unwrap();
    assert_eq!(parse(&out).unwrap(), k);
}

#[test]
fn edit_one_binding() {
    let s = src();
    let k = parse(&s).unwrap();
    let mut b = k.layer("SYM").unwrap().bindings.clone();
    b[0] = Binding::parse("&kp EXCL").unwrap();
    let out = replace_layer_bindings(&s, "sym", &b, &[10, 10, 12, 6]).unwrap();
    let k2 = parse(&out).unwrap();
    let mut expect = k.clone();
    expect.layers[3].bindings[0] = b[0].clone();
    assert_eq!(k2, expect);

    // Differs only inside SYM's bindings block.
    let node = s.find("sym_layer").unwrap();
    let open = node + s[node..].find("bindings = <").unwrap() + "bindings = <".len();
    let close = open + s[open..].find(">;").unwrap();
    assert!(out.starts_with(&s[..open]));
    assert!(out.ends_with(&s[close..]));
}

#[test]
fn errors() {
    let s = src();
    assert!(replace_layer_bindings(&s, "NOPE", &[], &[]).is_err());
    assert!(replace_layer_bindings(&s, "SYM", &[], &[1]).is_err());
}
