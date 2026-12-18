//! Totem key geometry in terminal cells, built as a `zmk_layout::PhysicalLayout`.
//!
//! Row structure (position numbers follow the keymap): rows of 10, 10, 12 (the outer
//! Esc/TMUX keys sit on this one) and 6 thumb keys, with a modest column stagger.

use zmk_layout::{Hand, KeyGeom, PhysicalLayout};

/// Rows of the Totem keymap.
pub const TOTEM_ROWS: [usize; 4] = [10, 10, 12, 6];
/// Key height in terminal lines.
pub const KEY_H: u16 = 3;
/// Lines each column sits lower than the highest one (pinky, ring, middle, index, inner).
const STAGGER: [u16; 5] = [2, 1, 0, 1, 1];

/// Geometry for keys `key_w` cells wide. `x`/`y`/`w`/`h` are in terminal cells.
pub fn totem_layout(key_w: u16) -> PhysicalLayout {
    let kw = f32::from(key_w);
    let gap = (kw / 2.0).round();
    let right0 = 6.0 * kw + gap; // x of the right hand's inner column (col 0)
    let key = |x: f32, y: u16| KeyGeom {
        w: kw,
        h: f32::from(KEY_H),
        x,
        y: f32::from(y),
        r: 0.0,
        rx: 0.0,
        ry: 0.0,
    };
    let row_y = |row: u16, col: usize| row * KEY_H + STAGGER[col];
    let mut keys = Vec::with_capacity(38);
    // Rows 0 and 1: left cols 0..5 at x = (1 + col) * kw, right cols 0..5 mirrored.
    for row in 0..2u16 {
        for col in 0..5 {
            keys.push(key((1 + col) as f32 * kw, row_y(row, col)));
        }
        for col in 0..5 {
            // Right col 0 is the inner index finger: stagger mirrors the left hand.
            keys.push(key(right0 + col as f32 * kw, row_y(row, 4 - col)));
        }
    }
    // Row 2: left outer (Esc), left cols, right cols, right outer (TMUX).
    keys.push(key(0.0, row_y(2, 0)));
    for col in 0..5 {
        keys.push(key((1 + col) as f32 * kw, row_y(2, col)));
    }
    for col in 0..5 {
        keys.push(key(right0 + col as f32 * kw, row_y(2, 4 - col)));
    }
    keys.push(key(right0 + 5.0 * kw, row_y(2, 0)));
    // Thumbs: three under each inner side.
    let ty = 3 * KEY_H + 1;
    for i in 0..3 {
        keys.push(key((3 + i) as f32 * kw, ty));
    }
    for i in 0..3 {
        keys.push(key(right0 + i as f32 * kw, ty));
    }
    PhysicalLayout {
        node: "totem_cells".into(),
        display_name: "TOTEM".into(),
        keys,
    }
}

/// Pixel-ish size (cells wide, lines high) of the drawn keyboard.
pub fn picture_size(key_w: u16) -> (u16, u16) {
    let l = totem_layout(key_w);
    let (_, _, max_x, max_y) = l.bounds();
    (max_x.ceil() as u16, max_y.ceil() as u16)
}

pub fn hand_of(layout: &PhysicalLayout, pos: usize) -> Option<Hand> {
    layout.hand(pos)
}

pub fn hand_name(h: Hand) -> &'static str {
    match h {
        Hand::Left => "left",
        Hand::Right => "right",
    }
}

/// True for the six thumb keys.
pub fn is_thumb(pos: usize) -> bool {
    (32..38).contains(&pos)
}

/// Short description of a key's place, such as "right inner thumb".
pub fn describe_position(layout: &PhysicalLayout, pos: usize) -> String {
    let hand = hand_of(layout, pos).map(hand_name).unwrap_or("?");
    if is_thumb(pos) {
        // Number from the centre of the keyboard outwards.
        let from_centre = if pos < 35 { 34 - pos } else { pos - 35 };
        let name = ["inner", "middle", "outer"][from_centre.min(2)];
        format!("{hand} {name} thumb")
    } else {
        format!("{hand} hand")
    }
}
