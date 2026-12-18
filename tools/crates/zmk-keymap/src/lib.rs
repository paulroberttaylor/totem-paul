//! Parser and layer writer for ZMK `.keymap` (devicetree) files.

use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

/// Errors produced while parsing or rewriting a keymap.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("keymap syntax error: {0}")]
    Syntax(String),
    #[error("invalid binding: {0}")]
    Binding(String),
    #[error("no layer matching {0:?}")]
    LayerNotFound(String),
    #[error("row lengths sum to {rows} but {count} bindings were given")]
    RowMismatch { rows: usize, count: usize },
}

/// One key binding such as `&mt LALT A`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Binding {
    /// Behaviour name without the leading `&`.
    pub behavior: String,
    pub params: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Layer {
    pub node: String,
    pub name: Option<String>,
    pub bindings: Vec<Binding>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Combo {
    pub name: String,
    pub key_positions: Vec<usize>,
    pub binding: Binding,
    pub timeout_ms: Option<u32>,
    pub layers: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Macro {
    pub label: String,
    pub bindings_raw: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Keymap {
    pub defines: BTreeMap<String, String>,
    pub layers: Vec<Layer>,
    pub combos: Vec<Combo>,
    pub macros: Vec<Macro>,
}

/// Split the inside of a `< ... >` into whitespace-separated tokens,
/// keeping parenthesised groups together.
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn bindings_from_tokens(toks: &[String]) -> Result<Vec<Binding>, Error> {
    let mut out: Vec<Binding> = Vec::new();
    for t in toks {
        if let Some(name) = t.strip_prefix('&') {
            if name.is_empty() {
                return Err(Error::Binding("lone '&'".into()));
            }
            out.push(Binding {
                behavior: name.to_string(),
                params: vec![],
            });
        } else if let Some(b) = out.last_mut() {
            b.params.push(t.clone());
        } else {
            return Err(Error::Binding(format!(
                "token {t:?} appears before any &behavior"
            )));
        }
    }
    Ok(out)
}

fn parse_bindings(s: &str) -> Result<Vec<Binding>, Error> {
    bindings_from_tokens(&tokens(s))
}

impl Binding {
    /// Parse a single binding like `&mt LALT A`.
    pub fn parse(s: &str) -> Result<Binding, Error> {
        let mut v = parse_bindings(s)?;
        match v.len() {
            1 => Ok(v.remove(0)),
            n => Err(Error::Binding(format!(
                "expected exactly one binding in {s:?}, found {n}"
            ))),
        }
    }

    pub fn to_zmk(&self) -> String {
        let mut s = format!("&{}", self.behavior);
        for p in &self.params {
            s.push(' ');
            s.push_str(p);
        }
        s
    }

    pub fn is_transparent(&self) -> bool {
        self.behavior == "trans"
    }

    pub fn is_hold_tap(&self) -> bool {
        matches!(self.behavior.as_str(), "mt" | "lt") && self.params.len() == 2
    }

    /// Tap output: `kp X` -> X; `mt M K` / `lt L K` -> K.
    pub fn tap(&self) -> Option<&str> {
        match (self.behavior.as_str(), self.params.as_slice()) {
            ("kp", [k]) => Some(k),
            ("mt" | "lt", [_, k]) => Some(k),
            _ => None,
        }
    }

    /// Hold output: `mt M K` -> M; `lt L K` -> L.
    pub fn hold(&self) -> Option<&str> {
        match (self.behavior.as_str(), self.params.as_slice()) {
            ("mt" | "lt", [h, _]) => Some(h),
            _ => None,
        }
    }
}

impl Keymap {
    pub fn layer(&self, name_or_node: &str) -> Option<&Layer> {
        self.layer_index(name_or_node).map(|i| &self.layers[i])
    }

    pub fn layer_index(&self, name_or_node: &str) -> Option<usize> {
        find_index(
            self.layers
                .iter()
                .map(|l| (l.name.as_deref(), l.node.as_str())),
            name_or_node,
        )
    }

    /// Resolve a layer parameter (`NUM` via `#define`, or a literal number) to an index.
    pub fn resolve_layer(&self, param: &str) -> Option<usize> {
        let p = param.trim();
        let num = p
            .parse::<usize>()
            .ok()
            .or_else(|| self.defines.get(p).and_then(|v| v.trim().parse().ok()));
        match num {
            Some(n) if n < self.layers.len() => Some(n),
            Some(_) => None,
            None => self.layer_index(p),
        }
    }
}

fn find_index<'a>(
    items: impl Iterator<Item = (Option<&'a str>, &'a str)> + Clone,
    key: &str,
) -> Option<usize> {
    items
        .clone()
        .position(|(n, _)| n.is_some_and(|n| n.eq_ignore_ascii_case(key)))
        .or_else(|| {
            items
                .clone()
                .position(|(_, node)| node.eq_ignore_ascii_case(key))
        })
}

// ---------------------------------------------------------------------------
// Low-level devicetree scanning
// ---------------------------------------------------------------------------

/// Replace comments with spaces (keeping newlines and byte offsets intact).
fn strip_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
            i += 1;
        } else if c == b'"' {
            in_str = true;
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                out[i] = b' ';
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                if b[i] != b'\n' {
                    out[i] = b' ';
                }
                i += 1;
            }
            if i < b.len() {
                out[i] = b' ';
                out[i + 1] = b' ';
                i += 2;
            }
        } else {
            i += 1;
        }
    }
    // Only ASCII bytes were replaced, by ASCII spaces, at char boundaries.
    String::from_utf8(out).unwrap_or_else(|_| src.to_string())
}

const DIRECTIVES: [&str; 9] = [
    "include", "define", "undef", "ifdef", "ifndef", "if", "else", "endif", "pragma",
];

/// Blank out preprocessor lines (offsets preserved) and collect `#define`s.
fn preprocess(stripped: &str) -> (String, BTreeMap<String, String>) {
    let mut out = String::with_capacity(stripped.len());
    let mut defines = BTreeMap::new();
    for line in stripped.split_inclusive('\n') {
        let t = line.trim_start();
        let directive = t.strip_prefix('#').and_then(|r| {
            let word: String = r
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect();
            DIRECTIVES
                .contains(&word.as_str())
                .then_some((word, r.trim_start()))
        });
        match directive {
            Some((word, rest)) => {
                if word == "define" {
                    let body = rest["define".len()..].trim();
                    let name_end = body
                        .find(|c: char| c.is_whitespace() || c == '(')
                        .unwrap_or(body.len());
                    let (name, val) = body.split_at(name_end);
                    if !name.is_empty() && !val.starts_with('(') {
                        defines.insert(name.to_string(), val.trim().to_string());
                    }
                }
                out.extend(line.chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
            }
            None => out.push_str(line),
        }
    }
    (out, defines)
}

#[derive(Debug, Default)]
struct Prop {
    name: String,
    value: String,
    /// Byte offsets of the first `<` and its matching `>` in the source.
    angle: Option<(usize, usize)>,
}

#[derive(Debug, Default)]
struct Node {
    label: Option<String>,
    name: String,
    props: Vec<Prop>,
    children: Vec<Node>,
}

impl Node {
    fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }
    fn has_compatible(&self, c: &str) -> bool {
        self.prop("compatible")
            .is_some_and(|p| p.value.contains(&format!("\"{c}\"")))
    }
}

fn parse_block(s: &str, pos: &mut usize, top: bool) -> Result<Node, Error> {
    let b = s.as_bytes();
    let mut node = Node::default();
    loop {
        while *pos < b.len() && b[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
        if *pos >= b.len() {
            if top {
                return Ok(node);
            }
            return Err(Error::Syntax(format!("unterminated node {:?}", node.name)));
        }
        if b[*pos] == b'}' {
            if top {
                return Err(Error::Syntax(format!("unmatched '}}' at byte {}", *pos)));
            }
            *pos += 1;
            while *pos < b.len() && b[*pos].is_ascii_whitespace() {
                *pos += 1;
            }
            if b.get(*pos) == Some(&b';') {
                *pos += 1;
            }
            return Ok(node);
        }
        let start = *pos;
        let (mut in_str, mut in_angle) = (false, false);
        while *pos < b.len() {
            let c = b[*pos];
            if in_str {
                if c == b'\\' {
                    *pos += 1;
                } else if c == b'"' {
                    in_str = false;
                }
            } else {
                match c {
                    b'"' => in_str = true,
                    b'<' => in_angle = true,
                    b'>' => in_angle = false,
                    b';' | b'{' | b'}' if !in_angle => break,
                    _ => {}
                }
            }
            *pos += 1;
        }
        let head = &s[start..(*pos).min(b.len())];
        let term = b.get(*pos).copied();
        match term {
            Some(b'{') => {
                *pos += 1;
                let mut child = parse_block(s, pos, false)?;
                let h = head.trim();
                match h.split_once(':') {
                    Some((l, n)) => {
                        child.label = Some(l.trim().to_string());
                        child.name = n.trim().to_string();
                    }
                    None => child.name = h.to_string(),
                }
                node.children.push(child);
            }
            Some(b';') | Some(b'}') | None => {
                if term == Some(b';') {
                    *pos += 1;
                }
                if head.trim().is_empty() {
                    continue;
                }
                let (name, value, voff) = match head.split_once('=') {
                    Some((n, v)) => (n.trim(), v, start + n.len() + 1),
                    None => (head.trim(), "", start + head.len()),
                };
                let angle = value
                    .find('<')
                    .and_then(|lt| value[lt..].find('>').map(|gt| (voff + lt, voff + lt + gt)));
                node.props.push(Prop {
                    name: name.to_string(),
                    value: value.trim().to_string(),
                    angle,
                });
            }
            _ => unreachable!(),
        }
    }
}

fn collect<'a>(n: &'a Node, pred: &dyn Fn(&Node) -> bool, out: &mut Vec<&'a Node>) {
    if pred(n) {
        out.push(n);
    }
    for c in &n.children {
        collect(c, pred, out);
    }
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

fn angle_inner(p: &Prop) -> &str {
    let v = p.value.trim();
    v.strip_prefix('<')
        .and_then(|r| r.split('>').next())
        .unwrap_or("")
}

struct Doc {
    root: Node,
    defines: BTreeMap<String, String>,
}

fn load(src: &str) -> Result<Doc, Error> {
    let (code, defines) = preprocess(&strip_comments(src));
    let mut pos = 0;
    let root = parse_block(&code, &mut pos, true)?;
    Ok(Doc { root, defines })
}

fn keymap_layers(doc: &Doc) -> Vec<&Node> {
    let mut maps = Vec::new();
    collect(&doc.root, &|n| n.has_compatible("zmk,keymap"), &mut maps);
    maps.iter()
        .flat_map(|m| m.children.iter())
        .filter(|c| c.prop("bindings").is_some())
        .collect()
}

fn layer_name(n: &Node) -> Option<String> {
    n.prop("display-name")
        .or_else(|| n.prop("label"))
        .map(|p| unquote(&p.value))
}

pub fn parse(src: &str) -> Result<Keymap, Error> {
    let doc = load(src)?;
    let mut layers = Vec::new();
    for n in keymap_layers(&doc) {
        let p = n.prop("bindings").expect("filtered above");
        layers.push(Layer {
            node: n.name.clone(),
            name: layer_name(n),
            bindings: parse_bindings(angle_inner(p))
                .map_err(|e| Error::Binding(format!("layer {}: {e}", n.name)))?,
        });
    }

    let num = |t: &str| -> Result<usize, Error> {
        t.parse::<usize>()
            .ok()
            .or_else(|| doc.defines.get(t).and_then(|v| v.trim().parse().ok()))
            .ok_or_else(|| Error::Syntax(format!("not a number: {t:?}")))
    };

    let mut combos = Vec::new();
    let mut combo_parents = Vec::new();
    collect(
        &doc.root,
        &|n| n.has_compatible("zmk,combos"),
        &mut combo_parents,
    );
    for parent in combo_parents {
        for c in &parent.children {
            let kp = c
                .prop("key-positions")
                .ok_or_else(|| Error::Syntax(format!("combo {} has no key-positions", c.name)))?;
            let key_positions = tokens(angle_inner(kp))
                .iter()
                .map(|t| num(t))
                .collect::<Result<Vec<_>, _>>()?;
            let bp = c
                .prop("bindings")
                .ok_or_else(|| Error::Syntax(format!("combo {} has no bindings", c.name)))?;
            let binding = parse_bindings(angle_inner(bp))?
                .into_iter()
                .next()
                .ok_or_else(|| Error::Syntax(format!("combo {} has empty bindings", c.name)))?;
            let timeout_ms = c
                .prop("timeout-ms")
                .and_then(|p| angle_inner(p).trim().parse().ok());
            let layers = c.prop("layers").map(|p| tokens(angle_inner(p)));
            combos.push(Combo {
                name: c.name.clone(),
                key_positions,
                binding,
                timeout_ms,
                layers,
            });
        }
    }

    let mut macro_nodes = Vec::new();
    collect(
        &doc.root,
        &|n| n.has_compatible("zmk,behavior-macro"),
        &mut macro_nodes,
    );
    let macros = macro_nodes
        .into_iter()
        .map(|n| Macro {
            label: n.label.clone().unwrap_or_else(|| n.name.clone()),
            bindings_raw: n
                .prop("bindings")
                .map(|p| angle_inner(p).trim().to_string())
                .unwrap_or_default(),
        })
        .collect();

    Ok(Keymap {
        defines: doc.defines,
        layers,
        combos,
        macros,
    })
}

pub fn parse_file(path: impl AsRef<Path>) -> Result<Keymap, Error> {
    let path = path.as_ref();
    let src = std::fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    parse(&src)
}

/// Character a ZMK keycode types when tapped with no modifiers, if any.
pub fn keycode_char(code: &str) -> Option<char> {
    let c = match code {
        "SPACE" => ' ',
        "SEMI" | "SEMICOLON" => ';',
        "COMMA" => ',',
        "DOT" | "PERIOD" => '.',
        "FSLH" | "SLASH" => '/',
        "MINUS" => '-',
        "EQUAL" => '=',
        "SQT" | "SINGLE_QUOTE" | "APOS" | "APOSTROPHE" => '\'',
        "GRAVE" => '`',
        "BSLH" | "BACKSLASH" => '\\',
        "LBKT" | "LEFT_BRACKET" => '[',
        "RBKT" | "RIGHT_BRACKET" => ']',
        "EXCL" | "EXCLAMATION" => '!',
        "AT" | "AT_SIGN" => '@',
        "HASH" | "POUND" => '#',
        "DLLR" | "DOLLAR" => '$',
        "PRCNT" | "PERCENT" => '%',
        "CARET" => '^',
        "AMPS" | "AMPERSAND" => '&',
        "ASTRK" | "ASTERISK" | "STAR" => '*',
        "LPAR" | "LEFT_PARENTHESIS" => '(',
        "RPAR" | "RIGHT_PARENTHESIS" => ')',
        "UNDER" | "UNDERSCORE" => '_',
        "PLUS" => '+',
        "TILDE" => '~',
        "PIPE" => '|',
        "COLON" => ':',
        "DQT" | "DOUBLE_QUOTES" => '"',
        "LT" | "LESS_THAN" => '<',
        "GT" | "GREATER_THAN" => '>',
        "QMARK" | "QUESTION" => '?',
        "LBRC" | "LEFT_BRACE" => '{',
        "RBRC" | "RIGHT_BRACE" => '}',
        _ => {
            let b = code.as_bytes();
            if b.len() == 1 && b[0].is_ascii_uppercase() {
                return Some(b[0].to_ascii_lowercase() as char);
            }
            if b.len() == 2 && b[0] == b'N' && b[1].is_ascii_digit() {
                return Some(b[1] as char);
            }
            return None;
        }
    };
    Some(c)
}

/// Replace the `bindings = < ... >;` of one layer, formatted into rows of
/// `row_lengths`. Everything outside the angle brackets is left untouched.
pub fn replace_layer_bindings(
    src: &str,
    layer: &str,
    bindings: &[Binding],
    row_lengths: &[usize],
) -> Result<String, Error> {
    let total: usize = row_lengths.iter().sum();
    if total != bindings.len() {
        return Err(Error::RowMismatch {
            rows: total,
            count: bindings.len(),
        });
    }
    let doc = load(src)?;
    let layers = keymap_layers(&doc);
    let names: Vec<Option<String>> = layers.iter().map(|n| layer_name(n)).collect();
    let idx = find_index(
        names
            .iter()
            .zip(&layers)
            .map(|(nm, n)| (nm.as_deref(), n.name.as_str())),
        layer,
    )
    .ok_or_else(|| Error::LayerNotFound(layer.to_string()))?;
    let (open, close) = layers[idx]
        .prop("bindings")
        .and_then(|p| p.angle)
        .ok_or_else(|| Error::Syntax(format!("layer {layer} has no <...> bindings")))?;

    let line_start = src[..open].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line_start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let row_indent = format!("{indent}    ");

    let cells: Vec<String> = bindings.iter().map(Binding::to_zmk).collect();
    let mut rows: Vec<&[String]> = Vec::new();
    let mut at = 0;
    for &n in row_lengths {
        rows.push(&cells[at..at + n]);
        at += n;
    }
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..ncols)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| s.len())
                .max()
                .unwrap_or(0)
        })
        .collect();

    let mut body = String::from("\n");
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(c, s)| format!("{s:<w$}", w = widths[c]))
            .collect();
        body.push_str(&row_indent);
        body.push_str(line.join("    ").trim_end());
        body.push('\n');
    }
    body.push_str(&indent);

    Ok(format!("{}{}{}", &src[..=open], body, &src[close..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_round_trip() {
        let b = Binding::parse("&mt LALT A").unwrap();
        assert_eq!(b.behavior, "mt");
        assert_eq!(b.params, ["LALT", "A"]);
        assert_eq!(b.to_zmk(), "&mt LALT A");
        let b = Binding::parse("&kp LS(LA(X))").unwrap();
        assert_eq!(b.params, ["LS(LA(X))"]);
        assert_eq!(b.tap(), Some("LS(LA(X))"));
        assert_eq!(b.hold(), None);
        assert!(Binding::parse("&kp A &kp B").is_err());
        assert!(Binding::parse("kp A").is_err());
        assert!(Binding::parse("").is_err());
    }

    #[test]
    fn comments_with_punctuation() {
        let src = r#"
#define ONE 1
/ {
  keymap {
    compatible = "zmk,keymap";
    a_layer {
      label = "A"; // x = <1 2> unlock; { }
      /* multi = <
         line > */
      bindings = <&kp A &mt LS(LC(X)) B>;
    };
    b_layer {
      display-name = "B";
      bindings = <&trans>;
    };
  };
};
"#;
        let k = parse(src).unwrap();
        assert_eq!(k.layers.len(), 2);
        assert_eq!(k.layers[0].name.as_deref(), Some("A"));
        assert_eq!(k.layers[0].bindings.len(), 2);
        assert_eq!(k.layers[0].bindings[1].params, ["LS(LC(X))", "B"]);
        assert_eq!(k.resolve_layer("ONE"), Some(1));
        let out = replace_layer_bindings(src, "a", &k.layers[0].bindings, &[1, 1]).unwrap();
        assert_eq!(parse(&out).unwrap(), k);
    }

    #[test]
    fn garbage_does_not_panic() {
        assert!(parse("/ { keymap {").is_err());
        assert!(parse("}").is_err());
        assert!(parse("").is_ok());
    }
}
