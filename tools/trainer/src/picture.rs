//! Draws any keymap layer as a picture of the Totem.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::collections::HashMap;
use zmk_keymap::Keymap;

use crate::labels::binding_label;
use crate::layout::{KEY_H, is_thumb, picture_size, totem_layout};

/// Key width (cells) used when there is room, and the narrow fallback.
pub const WIDE_KEY: u16 = 7;
pub const NARROW_KEY: u16 = 6;

/// Per-key emphasis on top of the layer's own bindings.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// The next key to press.
    pub next: Option<usize>,
    /// The key just pressed.
    pub last: Option<usize>,
    /// Keys to hold, with the text to show on them.
    pub hold: Vec<(usize, String)>,
    /// Keys of a combo that also types the character.
    pub combo: Vec<usize>,
    /// Border/label colour overrides (heatmaps).
    pub heat: HashMap<usize, Color>,
}

pub const NEXT_COLOR: Color = Color::Indexed(75);
pub const HIT_COLOR: Color = Color::Green;
pub const HOLD_COLOR: Color = Color::Indexed(213);
pub const COMBO_COLOR: Color = Color::Indexed(214);
const BORDER: Color = Color::Indexed(240);
const THUMB_BORDER: Color = Color::Indexed(99);
const LABEL: Color = Color::Indexed(252);
const DIM: Color = Color::Indexed(244);

fn fit(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn centered(s: &str, width: usize) -> String {
    let s = fit(s, width);
    let n = s.chars().count();
    let left = (width - n) / 2;
    format!("{}{}{}", " ".repeat(left), s, " ".repeat(width - n - left))
}

fn put(buf: &mut Buffer, clip: Rect, x: u16, y: u16, s: &str, style: Style) {
    if y < clip.top() || y >= clip.bottom() {
        return;
    }
    for (cx, ch) in (x..).zip(s.chars()) {
        if cx >= clip.right() {
            break;
        }
        if cx >= clip.left() {
            buf[(cx, y)].set_char(ch).set_style(style);
        }
    }
}

/// Size in cells of the picture for `key_w`.
pub fn size(key_w: u16) -> (u16, u16) {
    picture_size(key_w)
}

/// Pick the key width that fits `avail_w` columns.
pub fn key_width_for(avail_w: u16) -> u16 {
    if avail_w >= picture_size(WIDE_KEY).0 {
        WIDE_KEY
    } else {
        NARROW_KEY
    }
}

/// Draw `layer` with its top-left corner at `area`'s top-left, clipped to `area`.
pub fn draw_layer(
    buf: &mut Buffer,
    area: Rect,
    km: &Keymap,
    layer: usize,
    marks: &Marks,
    key_w: u16,
) {
    let Some(l) = km.layers.get(layer) else {
        return;
    };
    let geom = totem_layout(key_w);
    let inner = usize::from(key_w) - 2;
    for (pos, g) in geom.keys.iter().enumerate() {
        let Some(b) = l.bindings.get(pos) else {
            continue;
        };
        let label = binding_label(b, km);
        let is_next = marks.next == Some(pos);
        let hold_mark = marks.hold.iter().find(|(p, _)| *p == pos);
        let is_last = marks.last == Some(pos);
        let is_combo = marks.combo.contains(&pos);
        let heat = marks.heat.get(&pos).copied();

        let (mut tap, mut hold) = (label.tap.clone(), label.hold.clone());
        let transparent = b.is_transparent() || b.behavior == "none";
        let base_border = if is_thumb(pos) { THUMB_BORDER } else { BORDER };
        let mut border = Style::default().fg(base_border);
        let mut text = Style::default().fg(if transparent { BORDER } else { LABEL });
        let mut hold_style = Style::default().fg(DIM);
        let emphasis = |c: Color| {
            (
                Style::default().fg(c),
                Style::default().fg(c).add_modifier(Modifier::BOLD),
            )
        };
        if let Some(c) = heat {
            (border, text) = emphasis(c);
            hold_style = Style::default().fg(c);
        }
        if is_combo {
            (border, text) = emphasis(COMBO_COLOR);
            hold_style = border;
        }
        if is_last {
            (border, text) = emphasis(HIT_COLOR);
            hold_style = border;
        }
        if let Some((_, what)) = hold_mark {
            (border, text) = emphasis(HOLD_COLOR);
            tap = what.clone();
            hold = "hold".into();
            hold_style = border;
        }
        if is_next {
            (border, text) = emphasis(NEXT_COLOR);
            hold_style = border;
        }
        text = text.add_modifier(if transparent {
            Modifier::DIM
        } else {
            Modifier::empty()
        });

        let x = area.x + g.x.round() as u16;
        let y = area.y + g.y.round() as u16;
        let w = usize::from(key_w);
        let top = format!("╭{}╮", "─".repeat(w - 2));
        let bottom = if hold.is_empty() {
            format!("╰{}╯", "─".repeat(w - 2))
        } else {
            let h = fit(&hold, inner);
            let n = h.chars().count();
            let left = (inner - n) / 2;
            format!(
                "╰{}{}{}╯",
                "─".repeat(left),
                h,
                "─".repeat(inner - n - left)
            )
        };
        put(buf, area, x, y, &top, border);
        put(buf, area, x, y + 1, "│", border);
        put(buf, area, x + 1, y + 1, &centered(&tap, inner), text);
        put(buf, area, x + key_w - 1, y + 1, "│", border);
        // Draw the bottom border, then re-colour the hold label dimmer.
        put(buf, area, x, y + KEY_H - 1, &bottom, border);
        if !hold.is_empty() {
            let h = fit(&hold, inner);
            let n = h.chars().count();
            let left = (inner - n) / 2;
            put(
                buf,
                area,
                x + 1 + left as u16,
                y + KEY_H - 1,
                &h,
                hold_style,
            );
        }
    }
}

/// Render a layer to plain text through ratatui's buffer (used by `--render-layers`).
pub fn layer_to_text(km: &Keymap, layer: usize, marks: &Marks, key_w: u16) -> String {
    let (w, h) = size(key_w);
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    draw_layer(&mut buf, area, km, layer, marks, key_w);
    buffer_to_text(&buf)
}

/// Plain text of a buffer, trailing spaces trimmed per line.
pub fn buffer_to_text(buf: &Buffer) -> String {
    let area = buf.area;
    let mut lines = Vec::new();
    for y in area.top()..area.bottom() {
        let mut line = String::new();
        for x in area.left()..area.right() {
            line.push_str(buf[(x, y)].symbol());
        }
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}
