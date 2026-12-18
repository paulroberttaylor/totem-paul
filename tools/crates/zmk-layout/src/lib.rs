//! Parse ZMK physical layouts (devicetree) and QMK/VIA `keyboard.json` layouts.

use regex::Regex;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("parse error: {0}")]
    Parse(String),
}

/// Key geometry in key units; `r` in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct KeyGeom {
    pub w: f32,
    pub h: f32,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub rx: f32,
    pub ry: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Hand {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PhysicalLayout {
    pub node: String,
    pub display_name: String,
    pub keys: Vec<KeyGeom>,
}

impl PhysicalLayout {
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// (min_x, min_y, max_x, max_y), where max includes key size; rotation ignored.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        if self.keys.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for k in &self.keys {
            b.0 = b.0.min(k.x);
            b.1 = b.1.min(k.y);
            b.2 = b.2.max(k.x + k.w);
            b.3 = b.3.max(k.y + k.h);
        }
        b
    }

    /// Left if the key's centre x is left of the centre of the bounds.
    pub fn hand(&self, pos: usize) -> Option<Hand> {
        let k = self.keys.get(pos)?;
        let (min_x, _, max_x, _) = self.bounds();
        let mid = (min_x + max_x) / 2.0;
        Some(if k.x + k.w / 2.0 < mid {
            Hand::Left
        } else {
            Hand::Right
        })
    }

    /// Scale x, w, rx by `unit_x_mm` and y, h, ry by `unit_y_mm`.
    pub fn to_mm(&self, unit_x_mm: f32, unit_y_mm: f32) -> Vec<KeyGeom> {
        self.keys
            .iter()
            .map(|k| KeyGeom {
                w: k.w * unit_x_mm,
                h: k.h * unit_y_mm,
                x: k.x * unit_x_mm,
                y: k.y * unit_y_mm,
                r: k.r,
                rx: k.rx * unit_x_mm,
                ry: k.ry * unit_y_mm,
            })
            .collect()
    }

    /// (col, row) cells at half-unit resolution, in key order.
    pub fn text_cells(&self) -> Vec<(usize, usize)> {
        self.keys
            .iter()
            .map(|k| {
                (
                    (k.x * 2.0).round().max(0.0) as usize,
                    (k.y * 2.0).round().max(0.0) as usize,
                )
            })
            .collect()
    }
}

fn strip_comments(src: &str) -> String {
    let block = Regex::new(r"(?s)/\*.*?\*/").unwrap();
    let s = block.replace_all(src, " ");
    s.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse one integer cell: `100`, `-25`, `(-25)`, `(25)`.
fn parse_cell(tok: &str) -> Result<i32, Error> {
    let t = tok
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    let t = t.replace(' ', "");
    t.parse::<i32>()
        .map_err(|_| Error::Parse(format!("bad number {tok:?}")))
}

fn parse_keys(body: &str) -> Result<Vec<KeyGeom>, Error> {
    // Entries look like <&key_physical_attrs 100 100 100 140 0 0 0>
    let entry = Regex::new(r"<\s*&key_physical_attrs([^>]*)>").unwrap();
    let cell = Regex::new(r"\(\s*[-+]?\d+\s*\)|[-+]?\d+").unwrap();
    let mut keys = Vec::new();
    for cap in entry.captures_iter(body) {
        let vals: Vec<i32> = cell
            .find_iter(&cap[1])
            .map(|m| parse_cell(m.as_str()))
            .collect::<Result<_, _>>()?;
        if vals.len() != 7 {
            return Err(Error::Parse(format!(
                "key_physical_attrs needs 7 values, got {}",
                vals.len()
            )));
        }
        let f = |i: usize| vals[i] as f32 / 100.0;
        keys.push(KeyGeom {
            w: f(0),
            h: f(1),
            x: f(2),
            y: f(3),
            r: f(4),
            rx: f(5),
            ry: f(6),
        });
    }
    Ok(keys)
}

/// Find all nodes with `compatible = "zmk,physical-layout"`.
pub fn parse_dtsi(src: &str) -> Result<Vec<PhysicalLayout>, Error> {
    let clean = strip_comments(src);
    let compat = Regex::new(r#"compatible\s*=\s*"zmk,physical-layout"\s*;"#).unwrap();
    let name_re = Regex::new(r#"display-name\s*=\s*"([^"]*)""#).unwrap();
    let mut out = Vec::new();
    for m in compat.find_iter(&clean) {
        // Walk back to the opening brace of the enclosing node.
        let before = &clean[..m.start()];
        let open = before
            .rfind('{')
            .ok_or_else(|| Error::Parse("no enclosing node".into()))?;
        let header = before[..open].trim_end();
        let head_line = header.rsplit([';', '}', '{']).next().unwrap_or("").trim();
        let node = head_line
            .split(':')
            .next_back()
            .unwrap_or("")
            .trim()
            .to_string();
        // Find the matching close brace.
        let mut depth = 0usize;
        let mut end = clean.len();
        for (i, c) in clean[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &clean[open..end];
        let display_name = name_re
            .captures(body)
            .map(|c| c[1].to_string())
            .unwrap_or_else(|| node.clone());
        out.push(PhysicalLayout {
            node,
            display_name,
            keys: parse_keys(body)?,
        });
    }
    Ok(out)
}

pub fn parse_dtsi_file(path: impl AsRef<Path>) -> Result<Vec<PhysicalLayout>, Error> {
    parse_dtsi(&std::fs::read_to_string(path)?)
}

/// Parse the first layout of a QMK/VIA `keyboard.json` / `info.json`.
pub fn parse_qmk_json(src: &str) -> Result<PhysicalLayout, Error> {
    let v: serde_json::Value = serde_json::from_str(src)?;
    let layouts = v
        .get("layouts")
        .and_then(|l| l.as_object())
        .ok_or_else(|| Error::Parse("no layouts object".into()))?;
    let (name, layout) = layouts
        .iter()
        .next()
        .ok_or_else(|| Error::Parse("empty layouts".into()))?;
    let arr = layout
        .get("layout")
        .and_then(|l| l.as_array())
        .ok_or_else(|| Error::Parse("no layout array".into()))?;
    let num = |k: &serde_json::Value, key: &str, default: f64| -> f32 {
        k.get(key).and_then(|x| x.as_f64()).unwrap_or(default) as f32
    };
    let keys = arr
        .iter()
        .map(|k| KeyGeom {
            w: num(k, "w", 1.0),
            h: num(k, "h", 1.0),
            x: num(k, "x", 0.0),
            y: num(k, "y", 0.0),
            r: num(k, "r", 0.0),
            rx: num(k, "rx", 0.0),
            ry: num(k, "ry", 0.0),
        })
        .collect();
    let display_name = v
        .get("keyboard_name")
        .and_then(|n| n.as_str())
        .unwrap_or(name)
        .to_string();
    Ok(PhysicalLayout {
        node: name.clone(),
        display_name,
        keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shield file is part of this repo, so a missing file is a test failure, not a skip.
    const DTSI: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../config/boards/shields/totem/totem.dtsi"
    );
    const QMK: &str = include_str!("../tests/fixtures/keyboard.json");

    fn totem() -> Option<PhysicalLayout> {
        let mut v = parse_dtsi_file(DTSI).expect("config/boards/shields/totem/totem.dtsi");
        assert_eq!(v.len(), 1);
        Some(v.remove(0))
    }

    #[test]
    fn totem_dtsi() {
        let Some(l) = totem() else { return };
        assert_eq!(l.display_name, "TOTEM");
        assert_eq!(l.node, "totem_layout");
        assert_eq!(l.len(), 38);
        assert_eq!(l.keys[0].x, 1.0);
        assert_eq!(l.keys[0].y, 1.4);
        assert_eq!((l.keys[20].x, l.keys[20].y), (0.0, 2.9));
    }

    #[test]
    fn hands() {
        let Some(l) = totem() else { return };
        for p in 0..38 {
            let left = (0..5).contains(&p)
                || (10..15).contains(&p)
                || (20..26).contains(&p)
                || (32..35).contains(&p);
            let want = if left { Hand::Left } else { Hand::Right };
            assert_eq!(l.hand(p), Some(want), "pos {p}");
        }
        assert_eq!(l.hand(38), None);
    }

    #[test]
    fn matches_qmk() {
        let Some(l) = totem() else { return };
        let q = parse_qmk_json(QMK).unwrap();
        assert_eq!(q.len(), 38);
        for (a, b) in l.keys.iter().zip(&q.keys) {
            assert!(
                (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4,
                "{a:?} {b:?}"
            );
        }
    }

    #[test]
    fn negative_values() {
        let src = r#"
        / { l: l {
            compatible = "zmk,physical-layout";
            display-name = "T";
            keys = <&key_physical_attrs 100 100 (-25) 50 (-1500) (-100) 20> // a
                 , <&key_physical_attrs 100 100 -5 0 0 0 0>
                 ;
        }; };"#;
        let v = parse_dtsi(src).unwrap();
        let k = &v[0].keys;
        assert_eq!(k.len(), 2);
        assert_eq!(k[0].x, -0.25);
        assert_eq!(k[0].r, -15.0);
        assert_eq!(k[0].rx, -1.0);
        assert_eq!(k[1].x, -0.05);
    }

    #[test]
    fn text_cells_unique() {
        let Some(l) = totem() else { return };
        let cells = l.text_cells();
        let set: std::collections::HashSet<_> = cells.iter().collect();
        assert_eq!(set.len(), cells.len());
    }

    #[test]
    fn to_mm_scales() {
        let q = parse_qmk_json(QMK).unwrap();
        let mm = q.to_mm(19.0, 18.0);
        assert_eq!(mm[0].x, 19.0);
        assert!((mm[0].y - 25.2).abs() < 1e-3);
    }
}
