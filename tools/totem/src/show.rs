//! `totem keymap show`: draw layers in the terminal on the Totem's shape.

use crate::keys::{binding_label, binding_short, row_col};
use zmk_keymap::{Combo, Keymap, Layer};

/// Characters per key (including one separating space).
const CELL_W: usize = 7;
const TEXT_W: usize = CELL_W - 1;

fn centered(s: &str) -> Vec<char> {
    let chars: Vec<char> = s.chars().take(TEXT_W).collect();
    let pad = TEXT_W - chars.len();
    let left = pad / 2;
    let mut out = vec![' '; left];
    out.extend(chars);
    out.resize(TEXT_W, ' ');
    out
}

/// Draw one layer. `cells` are `(col, row)` in half key units, one per position.
pub fn render_layer(km: &Keymap, layer: &Layer, cells: &[(usize, usize)]) -> String {
    let max_col = cells.iter().map(|c| c.0).max().unwrap_or(0);
    let line_of = |pos: usize, row: usize| {
        // Keymap row r starts at line 3r; the layout's column stagger (half units
        // below the row's baseline) is squashed to one line so rows stay readable.
        let r = row_col(pos).map_or(0, |rc| rc.0);
        3 * r + row.saturating_sub(2 * r).div_ceil(3)
    };
    let max_line = cells
        .iter()
        .enumerate()
        .map(|(p, c)| line_of(p, c.1))
        .max()
        .unwrap_or(0)
        + 2;
    let width = max_col * CELL_W / 2 + CELL_W;
    let mut grid = vec![vec![' '; width]; max_line + 1];
    for (pos, &(col, row)) in cells.iter().enumerate() {
        let Some(b) = layer.bindings.get(pos) else {
            continue;
        };
        let label = binding_label(b, km);
        let x = col * CELL_W / 2;
        let y = line_of(pos, row);
        for (dy, text) in [(0, &label.tap), (1, &label.hold)] {
            for (i, ch) in centered(text).into_iter().enumerate() {
                grid[y + dy][x + i] = ch;
            }
        }
    }
    let mut lines: Vec<String> = grid
        .into_iter()
        .map(|r| r.into_iter().collect::<String>().trim_end().to_string())
        .collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn combo_active_on(km: &Keymap, c: &Combo, layer_idx: usize) -> bool {
    match &c.layers {
        None => true,
        Some(ls) => ls.iter().any(|t| km.resolve_layer(t) == Some(layer_idx)),
    }
}

/// `W+F → \`` lines for the combos active on a layer.
pub fn render_combos(km: &Keymap, layer_idx: usize) -> String {
    let base = &km.layers[0];
    let mut out = String::new();
    for c in km
        .combos
        .iter()
        .filter(|c| combo_active_on(km, c, layer_idx))
    {
        let keys: Vec<String> = c
            .key_positions
            .iter()
            .map(|&p| {
                base.bindings
                    .get(p)
                    .map(|b| binding_label(b, km).tap)
                    .unwrap_or_else(|| format!("#{p}"))
            })
            .collect();
        let timeout = c
            .timeout_ms
            .map(|t| format!("  ({t} ms)"))
            .unwrap_or_default();
        let scope = match &c.layers {
            None => "  [all layers]".to_string(),
            Some(_) => String::new(),
        };
        out.push_str(&format!(
            "  {} → {}{timeout}{scope}\n",
            keys.join("+"),
            binding_short(&c.binding, km)
        ));
    }
    out
}

pub fn layer_title(l: &Layer) -> String {
    l.name.clone().unwrap_or_else(|| l.node.clone())
}

/// Render the requested layers (all if `only` is `None`).
pub fn render(km: &Keymap, cells: &[(usize, usize)], only: Option<usize>) -> String {
    let mut out = String::new();
    for (i, l) in km.layers.iter().enumerate() {
        if only.is_some_and(|o| o != i) {
            continue;
        }
        let title = layer_title(l);
        out.push_str(&format!("── {title} (layer {i}) ──\n"));
        out.push_str(&render_layer(km, l, cells));
        out.push('\n');
        let combos = render_combos(km, i);
        if !combos.is_empty() && i == 0 {
            out.push_str("\nCombos:\n");
            out.push_str(&combos);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{load_keymap, load_layout, test_repo};

    fn real() -> (Keymap, Vec<(usize, usize)>) {
        let root = test_repo();
        (
            load_keymap(&root).unwrap(),
            load_layout(&root).unwrap().text_cells(),
        )
    }

    #[test]
    fn base_layer_snapshot() {
        let (km, cells) = real();
        let s = render_layer(&km, &km.layers[0], &cells);
        let lines: Vec<&str> = s.lines().collect();
        // Top row: Q W F P B ... ; positions are staggered, so check content per line.
        assert!(s.contains('Q') && s.contains('W') && s.contains('F') && s.contains('P'));
        // Home-row mods show their hold symbol on the line below the tap letter.
        let a_line = lines.iter().position(|l| l.contains('A')).unwrap();
        assert!(lines[a_line + 1].contains('⌥'));
        assert!(s.contains("Del") && s.contains("NUM"));
        assert!(s.contains("TMUX") && s.contains("Esc"));
        assert!(s.contains(';'));
        // Right half sits to the right of the left half on the same line.
        let q = lines.iter().find(|l| l.contains('Q')).unwrap();
        let j = lines.iter().find(|l| l.contains('J')).unwrap();
        assert!(q.find('Q').unwrap() < j.find('J').unwrap());
    }

    #[test]
    fn other_layers() {
        let (km, cells) = real();
        let nav = render_layer(&km, &km.layers[1], &cells);
        assert!(nav.contains('▽') && nav.contains('←') && nav.contains("PgDn"));
        let mouse = render_layer(&km, &km.layers[4], &cells);
        assert!(mouse.contains("LClk") && mouse.contains("Ms←") && mouse.contains("Sc↓"));
        let num = render_layer(&km, &km.layers[2], &cells);
        assert!(num.contains("Unlock") && num.contains('7'));
        let sym = render_layer(&km, &km.layers[3], &cells);
        assert!(sym.contains('£') && sym.contains('@'));
    }

    #[test]
    fn combos_listed_under_base_only() {
        let (km, cells) = real();
        let all = render(&km, &cells, None);
        assert!(all.contains("F+P → ~"), "{all}");
        assert!(
            all.contains("ESC+TMUX") || all.contains("Esc+TMUX"),
            "{all}"
        );
        let nav = render(&km, &cells, Some(1));
        assert!(!nav.contains("Combos:"));
        assert!(nav.contains("NAV"));
    }

    #[test]
    fn fixed_width_cells() {
        let (km, cells) = real();
        let s = render_layer(&km, &km.layers[0], &cells);
        for l in s.lines() {
            assert!(l.chars().count() <= 15 * CELL_W);
        }
    }
}
