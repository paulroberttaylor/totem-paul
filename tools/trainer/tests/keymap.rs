//! Keymap-derived behaviour, checked against the real `config/totem.keymap`.

mod common;

use common::keymap;
use totem_trainer::keyinfo::{
    Reach, binding_char, code_char, combo_for_char, hold_key_for_layer, layer_name, locate,
    position_on_layer, reach, shift_hold_keys, typeable_on_layer,
};
use totem_trainer::layout::{describe_position, totem_layout};
use zmk_keymap::Action;

#[test]
fn eight_layers_with_display_names() {
    let km = keymap();
    assert_eq!(km.layers.len(), 8);
    let names: Vec<String> = (0..8).map(|i| layer_name(&km, i)).collect();
    assert_eq!(
        names,
        [
            "BASE", "NAV", "NUM", "SYM", "MOUSE", "GAME", "TERM", "ADJUST"
        ]
    );
}

#[test]
fn every_layer_has_38_bindings() {
    for l in &common::keymap().layers {
        assert_eq!(l.bindings.len(), 38, "{:?}", l.name);
    }
}

#[test]
fn base_layer_keys() {
    let km = keymap();
    let base = &km.layers[0];
    // (pos, behavior, tap, hold, typed char)
    #[allow(clippy::type_complexity)]
    let cases: &[(usize, &str, &str, Option<&str>, Option<char>)] = &[
        (0, "kp", "Q", None, Some('q')),
        (4, "kp", "B", None, Some('b')),
        (9, "kp", "SEMI", None, Some(';')),
        (10, "hml", "A", Some("LALT"), Some('a')),
        (12, "hml", "S", Some("LGUI"), Some('s')),
        (13, "hml", "T", Some("LSHFT"), Some('t')),
        (16, "hmr", "N", Some("RSHFT"), Some('n')),
        (20, "kp", "ESC", None, None),
        (24, "kp", "D", None, Some('d')),
        (27, "kp", "H", None, Some('h')),
        (33, "lt", "TAB", Some("NAV"), Some('\t')),
        (34, "kp", "SPACE", None, Some(' ')),
    ];
    for &(pos, behavior, tap, hold, ch) in cases {
        let b = &base.bindings[pos];
        assert_eq!(b.behavior, behavior, "pos {pos}");
        let t = km.tap_of(b).and_then(|a| a.key().map(str::to_string));
        assert_eq!(t.as_deref(), Some(tap), "pos {pos}");
        let h = match km.hold_of(b) {
            Some(Action::Layer(l)) => Some(l),
            other => other.and_then(|a| a.key().map(str::to_string)),
        };
        assert_eq!(h.as_deref(), hold, "pos {pos}");
        assert_eq!(binding_char(&km, b), ch, "pos {pos}");
    }
}

#[test]
fn num_layer_numbers() {
    let km = keymap();
    let num = &km.layers[2];
    assert_eq!(binding_char(&km, &num.bindings[6]), Some('7'));
    assert_eq!(binding_char(&km, &num.bindings[19]), Some('0'));
    let digits = typeable_on_layer(&km, 2)
        .values()
        .filter(|c| c.is_ascii_digit())
        .count();
    assert_eq!(digits, 10);
}

#[test]
fn sym_layer_symbols() {
    let km = keymap();
    let sym = &km.layers[3];
    assert_eq!(binding_char(&km, &sym.bindings[0]), Some('@'));
    assert_eq!(binding_char(&km, &sym.bindings[3]), Some('%'));
}

#[test]
fn combos() {
    let km = keymap();
    assert_eq!(km.combos.len(), 5);
    let want = [
        ("combo_tilde", Some('~')),
        ("combo_pipe", Some('|')),
        ("combo_backtick", Some('`')),
        ("combo_underscore", Some('_')),
        ("combo_mouse", None),
    ];
    for (c, (name, out)) in km.combos.iter().zip(want) {
        assert_eq!(c.name, name);
        assert_eq!(binding_char(&km, &c.binding), out, "{name}");
    }
    assert_eq!(combo_for_char(&km, '~').unwrap().key_positions, [2, 3]);
    assert!(combo_for_char(&km, 'a').is_none());
}

#[test]
fn keycode_chars() {
    for (code, ch) in [
        ("A", 'a'),
        ("SEMI", ';'),
        ("COMMA", ','),
        ("DOT", '.'),
        ("FSLH", '/'),
        ("BSLH", '\\'),
        ("N7", '7'),
        ("EXCL", '!'),
        ("AT", '@'),
        ("HASH", '#'),
        ("DLLR", '$'),
        ("PRCNT", '%'),
        ("CARET", '^'),
        ("AMPS", '&'),
        ("ASTRK", '*'),
        ("SQT", '\''),
        ("DQT", '"'),
        ("TILDE", '~'),
        ("GRAVE", '`'),
        ("UNDER", '_'),
        ("PIPE", '|'),
        ("LBRC", '{'),
        ("RBRC", '}'),
        ("LBKT", '['),
        ("RBKT", ']'),
        ("LPAR", '('),
        ("RPAR", ')'),
        ("PLUS", '+'),
        ("MINUS", '-'),
        ("EQUAL", '='),
        ("RET", '\n'),
        ("TAB", '\t'),
        ("LT", '<'),
        ("COLON", ':'),
        ("QMARK", '?'),
    ] {
        assert_eq!(code_char(code), Some(ch), "{code}");
    }
    assert_eq!(code_char("LSHFT"), None);
    assert_eq!(code_char("HOME"), None);
}

#[test]
fn hold_keys_for_layers() {
    let km = keymap();
    assert_eq!(hold_key_for_layer(&km, 1), Some(33)); // TAB/NAV
    assert_eq!(hold_key_for_layer(&km, 2), Some(32)); // DEL/NUM
    assert_eq!(hold_key_for_layer(&km, 3), Some(35)); // BSPC/SYM
    assert_eq!(hold_key_for_layer(&km, 4), None); // MOUSE is a combo toggle
    assert_eq!(hold_key_for_layer(&km, 5), None); // GAME is toggled from ADJUST
    assert_eq!(hold_key_for_layer(&km, 6), Some(31)); // TMUX/TERM (custom hold-tap)
    assert_eq!(hold_key_for_layer(&km, 7), None); // ADJUST is a conditional layer
    assert_eq!(hold_key_for_layer(&km, 0), None);
}

#[test]
fn reaching_layers() {
    let km = keymap();
    assert_eq!(reach(&km, 0), Reach::Always);
    assert_eq!(reach(&km, 1), Reach::Hold(33));
    assert_eq!(reach(&km, 6), Reach::Hold(31));
    // ADJUST: hold NAV (Tab, 33) and SYM (Bspc, 35) together.
    assert_eq!(reach(&km, 7), Reach::Chord(vec![33, 35]));
    assert_eq!(reach(&km, 4), Reach::Other);
    assert_eq!(reach(&km, 5), Reach::Other);
}

#[test]
fn tmux_key_taps_the_prefix_macro() {
    let km = keymap();
    let b = &km.layers[0].bindings[31];
    assert_eq!(km.tap_of(b), Some(Action::Behavior("tmux_prefix".into())));
    assert_eq!(binding_char(&km, b), None);
}

#[test]
fn shift_keys_are_t_and_n() {
    assert_eq!(shift_hold_keys(&keymap()), [13, 16]);
}

#[test]
fn base_characters_stay_on_base() {
    let km = keymap();
    for (c, pos) in [
        ('q', 0),
        ('a', 10),
        ('z', 21),
        (',', 28),
        ('/', 30),
        (' ', 34),
    ] {
        let l = locate(&km, c).unwrap_or_else(|| panic!("{c:?}"));
        assert_eq!(
            (l.layer, l.pos, l.hold, l.shift),
            (0, pos, None, false),
            "{c:?}"
        );
    }
    let enter = locate(&km, '\n').unwrap();
    assert_eq!((enter.layer, enter.pos), (0, 36));
    let tab = locate(&km, '\t').unwrap();
    assert_eq!((tab.layer, tab.pos), (0, 33));
}

#[test]
fn symbols_resolve_to_sym_with_thumb_hold() {
    let km = keymap();
    let at = locate(&km, '@').unwrap();
    assert_eq!((at.layer, at.pos, at.hold), (3, 0, Some(35)));
    let pct = locate(&km, '%').unwrap();
    assert_eq!((pct.layer, pct.pos), (3, 3));
    for c in "!#$^&*+<>~|`'\"{}-=\\()[]_:?".chars() {
        let l = locate(&km, c).unwrap_or_else(|| panic!("{c:?} not located"));
        assert_eq!(l.layer, 3, "{c:?} should be on SYM");
        assert_eq!(l.hold, Some(35), "{c:?}");
    }
}

#[test]
fn symbols_on_both_sym_and_num_prefer_sym_but_digits_use_num() {
    let km = keymap();
    // '-', '=', '+', '~', '`' exist on NUM as well as SYM.
    for c in ['-', '=', '+', '~', '`'] {
        assert_eq!(locate(&km, c).unwrap().layer, 3, "{c:?}");
    }
    // ';' is on BASE and SYM: BASE wins.
    assert_eq!(locate(&km, ';').unwrap().layer, 0);
    let seven = locate(&km, '7').unwrap();
    assert_eq!((seven.layer, seven.pos, seven.hold), (2, 6, Some(32)));
    for c in "0123456789".chars() {
        assert_eq!(locate(&km, c).unwrap().layer, 2, "{c:?}");
    }
}

#[test]
fn uppercase_letters_need_shift_on_base() {
    let km = keymap();
    let l = locate(&km, 'A').unwrap();
    assert_eq!((l.layer, l.pos, l.shift), (0, 10, true));
}

#[test]
fn combo_hint_for_symbols_on_sym() {
    let km = keymap();
    let tilde = locate(&km, '~').unwrap();
    assert_eq!(tilde.layer, 3);
    assert_eq!(tilde.combo, Some(vec![2, 3]));
    assert_eq!(locate(&km, '@').unwrap().combo, None);
}

#[test]
fn untypeable_characters_are_not_located() {
    let km = keymap();
    assert!(locate(&km, '£').is_none());
    assert!(locate(&km, 'é').is_none());
}

#[test]
fn every_character_of_every_builtin_stage_is_located() {
    let km = keymap();
    for stage in totem_trainer::lesson::all_stages() {
        for k in &stage.keys {
            for c in k.chars() {
                assert!(locate(&km, c).is_some(), "{c:?} in {}", stage.name);
            }
        }
    }
    for s in totem_trainer::lesson::symbol_snippets()
        .iter()
        .chain(&totem_trainer::lesson::terminal_snippets())
    {
        for c in s.chars() {
            assert!(locate(&km, c).is_some(), "{c:?} in {s:?}");
        }
    }
}

#[test]
fn last_typed_position_on_a_layer() {
    let km = keymap();
    assert_eq!(position_on_layer(&km, 0, 'a'), Some(10));
    assert_eq!(position_on_layer(&km, 3, '@'), Some(0));
    assert_eq!(position_on_layer(&km, 3, 'a'), None);
}

#[test]
fn totem_geometry_hands_and_rows() {
    use zmk_layout::Hand;
    let g = totem_layout(7);
    assert_eq!(g.len(), 38);
    for p in 0..38 {
        let left = (0..5).contains(&p)
            || (10..15).contains(&p)
            || (20..26).contains(&p)
            || (32..35).contains(&p);
        assert_eq!(
            g.hand(p),
            Some(if left { Hand::Left } else { Hand::Right }),
            "pos {p}"
        );
    }
    // Thumbs sit below every other key.
    let thumb_y = g.keys[32].y;
    assert!(g.keys[..32].iter().all(|k| k.y < thumb_y));
    // No two keys overlap.
    for (i, a) in g.keys.iter().enumerate() {
        for (j, b) in g.keys.iter().enumerate().skip(i + 1) {
            let overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
            assert!(!overlap, "keys {i} and {j} overlap");
        }
    }
    assert_eq!(describe_position(&g, 35), "right inner thumb");
    assert_eq!(describe_position(&g, 32), "left outer thumb");
}
