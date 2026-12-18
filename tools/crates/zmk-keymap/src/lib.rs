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
    /// Devicetree node name (`tmux_cmd` for `tmx: tmux_cmd`).
    pub node: String,
    pub display_name: Option<String>,
    /// `#binding-cells`: 0 for `zmk,behavior-macro`, 1 for one-param, 2 for two-param.
    pub binding_cells: usize,
    pub bindings_raw: String,
}

/// A custom `zmk,behavior-hold-tap` definition such as `hml` / `tmux_term`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HoldTap {
    /// Devicetree label, which is also the behaviour name used in bindings (`hml`).
    pub label: String,
    pub node: String,
    pub display_name: Option<String>,
    /// First entry of `bindings = <&HOLD>, <&TAP>` (behaviour name without `&`).
    pub hold_behavior: String,
    pub tap_behavior: String,
}

/// A `zmk,conditional-layers` rule: `then_layer` is active while all `if_layers` are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConditionalLayer {
    pub name: String,
    pub if_layers: Vec<String>,
    pub then_layer: String,
}

/// What one half of a hold-tap (or a plain key) does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// A keycode (`A`, `LC(B)`).
    Key(String),
    /// A modifier keycode (`LALT`).
    Modifier(String),
    /// A layer parameter (`TERM`, `2`); resolve with [`Keymap::resolve_layer`].
    Layer(String),
    /// Some other behaviour, by name (`tmux_prefix`).
    Behavior(String),
}

impl Action {
    pub fn key(&self) -> Option<&str> {
        match self {
            Action::Key(k) | Action::Modifier(k) => Some(k),
            _ => None,
        }
    }
}

/// True for plain modifier keycodes (`LALT`, `RCTL`, ...).
pub fn is_modifier(code: &str) -> bool {
    matches!(
        code,
        "LCTRL"
            | "LCTL"
            | "LCONTROL"
            | "RCTRL"
            | "RCTL"
            | "RCONTROL"
            | "LSHFT"
            | "LSHIFT"
            | "RSHFT"
            | "RSHIFT"
            | "LALT"
            | "RALT"
            | "LOPT"
            | "ROPT"
            | "LGUI"
            | "RGUI"
            | "LCMD"
            | "RCMD"
            | "LWIN"
            | "RWIN"
    )
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Keymap {
    pub defines: BTreeMap<String, String>,
    pub layers: Vec<Layer>,
    pub combos: Vec<Combo>,
    pub macros: Vec<Macro>,
    pub hold_taps: Vec<HoldTap>,
    pub conditional_layers: Vec<ConditionalLayer>,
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
    /// Custom hold-tap definition by behaviour name (`hml`).
    pub fn hold_tap(&self, behavior: &str) -> Option<&HoldTap> {
        self.hold_taps.iter().find(|h| h.label == behavior)
    }

    /// Hold-tap (built-in `mt`/`lt` or a custom one from the file) with both params.
    pub fn is_hold_tap(&self, b: &Binding) -> bool {
        b.params.len() == 2
            && (matches!(b.behavior.as_str(), "mt" | "lt") || self.hold_tap(&b.behavior).is_some())
    }

    /// What tapping this binding does: `kp X` -> Key(X); hold-taps -> their tap half.
    pub fn tap_of(&self, b: &Binding) -> Option<Action> {
        match (b.behavior.as_str(), b.params.as_slice()) {
            ("kp", [k]) => return Some(Action::Key(k.clone())),
            ("mt" | "lt", [_, k]) => return Some(Action::Key(k.clone())),
            _ => {}
        }
        let ht = self.hold_tap(&b.behavior)?;
        let [_, tap_param] = b.params.as_slice() else {
            return None;
        };
        Some(Self::half(&ht.tap_behavior, tap_param))
    }

    /// What holding this binding does: `mt M K` -> Modifier(M); `lt L K` -> Layer(L);
    /// custom hold-taps -> by their hold behaviour (`&kp` -> key/modifier, `&mo` -> layer).
    pub fn hold_of(&self, b: &Binding) -> Option<Action> {
        match (b.behavior.as_str(), b.params.as_slice()) {
            ("mt", [h, _]) => return Some(Self::key_action(h)),
            ("lt", [l, _]) => return Some(Action::Layer(l.clone())),
            _ => {}
        }
        let ht = self.hold_tap(&b.behavior)?;
        let [hold_param, _] = b.params.as_slice() else {
            return None;
        };
        Some(Self::half(&ht.hold_behavior, hold_param))
    }

    fn key_action(code: &str) -> Action {
        if is_modifier(code) {
            Action::Modifier(code.to_string())
        } else {
            Action::Key(code.to_string())
        }
    }

    fn half(behavior: &str, param: &str) -> Action {
        match behavior {
            "kp" => Self::key_action(param),
            "mo" | "tog" | "to" | "sl" | "lt" => Action::Layer(param.to_string()),
            // Zero-cell behaviours (macros) ignore the param.
            other => Action::Behavior(other.to_string()),
        }
    }

    /// Keycode typed when tapped (`kp`, or the tap half of a hold-tap), if it is a key.
    pub fn tap_key(&self, b: &Binding) -> Option<String> {
        match self.tap_of(b)? {
            Action::Key(k) | Action::Modifier(k) => Some(k),
            _ => None,
        }
    }

    /// Layer index reached by holding this binding (`lt`, or a hold-tap whose hold is `&mo`).
    pub fn hold_layer(&self, b: &Binding) -> Option<usize> {
        match self.hold_of(b)? {
            Action::Layer(l) => self.resolve_layer(&l),
            _ => None,
        }
    }

    /// Layers that must all be active to turn on conditional layer `layer`.
    pub fn conditional_requirements(&self, layer: usize) -> Option<Vec<usize>> {
        self.conditional_layers.iter().find_map(|c| {
            (self.resolve_layer(&c.then_layer) == Some(layer)).then(|| {
                c.if_layers
                    .iter()
                    .filter_map(|l| self.resolve_layer(l))
                    .collect()
            })
        })
    }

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

/// Contents of every `<...>` group of a property (`<&kp>, <&kp>` gives two).
fn angle_groups(p: &Prop) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = p.value.as_str();
    while let Some(lt) = rest.find('<') {
        let Some(gt) = rest[lt..].find('>') else {
            break;
        };
        out.push(&rest[lt + 1..lt + gt]);
        rest = &rest[lt + gt + 1..];
    }
    out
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
        &|n| {
            n.has_compatible("zmk,behavior-macro")
                || n.has_compatible("zmk,behavior-macro-one-param")
                || n.has_compatible("zmk,behavior-macro-two-param")
        },
        &mut macro_nodes,
    );
    let macros = macro_nodes
        .into_iter()
        .map(|n| Macro {
            label: n.label.clone().unwrap_or_else(|| n.name.clone()),
            node: n.name.clone(),
            display_name: n.prop("display-name").map(|p| unquote(&p.value)),
            binding_cells: if n.has_compatible("zmk,behavior-macro-one-param") {
                1
            } else if n.has_compatible("zmk,behavior-macro-two-param") {
                2
            } else {
                0
            },
            bindings_raw: n
                .prop("bindings")
                .map(|p| angle_inner(p).trim().to_string())
                .unwrap_or_default(),
        })
        .collect();

    let mut ht_nodes = Vec::new();
    collect(
        &doc.root,
        &|n| n.has_compatible("zmk,behavior-hold-tap"),
        &mut ht_nodes,
    );
    let hold_taps = ht_nodes
        .into_iter()
        .filter_map(|n| {
            let groups = angle_groups(n.prop("bindings")?);
            let name_of = |g: Option<&&str>| {
                g.and_then(|g| tokens(g).into_iter().next())
                    .and_then(|t| t.strip_prefix('&').map(str::to_string))
            };
            Some(HoldTap {
                label: n.label.clone().unwrap_or_else(|| n.name.clone()),
                node: n.name.clone(),
                display_name: n.prop("display-name").map(|p| unquote(&p.value)),
                hold_behavior: name_of(groups.first())?,
                tap_behavior: name_of(groups.get(1))?,
            })
        })
        .collect();

    let mut cl_parents = Vec::new();
    collect(
        &doc.root,
        &|n| n.has_compatible("zmk,conditional-layers"),
        &mut cl_parents,
    );
    let conditional_layers = cl_parents
        .into_iter()
        .flat_map(|p| p.children.iter())
        .filter_map(|c| {
            Some(ConditionalLayer {
                name: c.name.clone(),
                if_layers: tokens(angle_inner(c.prop("if-layers")?)),
                then_layer: tokens(angle_inner(c.prop("then-layer")?))
                    .into_iter()
                    .next()?,
            })
        })
        .collect();

    Ok(Keymap {
        defines: doc.defines,
        layers,
        combos,
        macros,
        hold_taps,
        conditional_layers,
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

/// tmux action name for the key sent after the prefix (`&tmx Z` -> `zoom`).
fn tmux_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "LS(T)" => "sesh",
        "LC(H)" => "win←",
        "LC(L)" => "win→",
        "C" => "new",
        "W" => "wins",
        "H" => "pane←",
        "J" => "pane↓",
        "K" => "pane↑",
        "L" => "pane→",
        "Z" => "zoom",
        "LBKT" => "copy",
        "RBKT" => "paste",
        "PRCNT" => "spl|",
        "DQT" => "spl—",
        "X" => "kill",
        "N1" => "win1",
        "N2" => "win2",
        "N3" => "win3",
        _ => return None,
    })
}

fn lower_key(code: &str) -> String {
    match code {
        "SPACE" => "␣".to_string(),
        c => keycode_char(c).map_or_else(|| c.to_lowercase(), |ch| ch.to_string()),
    }
}

/// Short key-cap text for behaviours that are not plain keys, if known:
/// `&tmx Z` -> `zoom`, `&ldr E` -> `␣e`, `&ldr2 B D` -> `␣bd`, `&dictate` -> `Dict`,
/// `&caps_word` -> `CapsW`, `&bt BT_SEL 2` -> `BT 2`, `&bt BT_CLR` -> `BTclr`,
/// `&out OUT_TOG` -> `Out`, `&bootloader` -> `Boot`.
pub fn behavior_label(b: &Binding) -> Option<String> {
    let ps = b.params.as_slice();
    Some(match (b.behavior.as_str(), ps) {
        ("tmx", [k]) => tmux_name(k).map_or_else(|| format!("t:{}", lower_key(k)), String::from),
        ("ldr", [k]) => format!("␣{}", lower_key(k)),
        ("ldr2", [a, b]) => format!("␣{}{}", lower_key(a), lower_key(b)),
        ("dictate", _) => "Dict".into(),
        ("caps_word", _) => "CapsW".into(),
        ("bootloader", _) => "Boot".into(),
        ("bt", [c, n]) if c == "BT_SEL" => format!("BT {n}"),
        ("bt", [c]) if c == "BT_CLR" => "BTclr".into(),
        ("bt", [c]) if c == "BT_CLR_ALL" => "BTclrA".into(),
        ("out", _) => "Out".into(),
        _ => return None,
    })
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

    const CUSTOM: &str = r#"
#define BASE 0
#define TERM 1
/ {
  behaviors {
    hml: home_row_mod_left {
      compatible = "zmk,behavior-hold-tap";
      display-name = "Home Row Mod (left)";
      #binding-cells = <2>;
      bindings = <&kp>, <&kp>;
    };
    tmux_term: tmux_term {
      compatible = "zmk,behavior-hold-tap";
      #binding-cells = <2>;
      bindings = <&mo>, <&tmux_prefix>;
    };
  };
  conditional_layers {
    compatible = "zmk,conditional-layers";
    adjust { if-layers = <BASE TERM>; then-layer = <2>; };
  };
  macros {
    tmux_prefix: tmux_prefix {
      compatible = "zmk,behavior-macro";
      display-name = "TMUX prefix";
      #binding-cells = <0>;
      bindings = <&macro_tap &kp LC(B)>;
    };
    tmx: tmux_cmd {
      compatible = "zmk,behavior-macro-one-param";
      display-name = "tmux";
      #binding-cells = <1>;
      bindings = <&macro_tap &kp LC(B)>, <&macro_param_1to1>, <&macro_tap &kp MACRO_PLACEHOLDER>;
    };
    ldr2: l2 {
      compatible = "zmk,behavior-macro-two-param";
      #binding-cells = <2>;
      bindings = <&macro_tap &kp SPACE>;
    };
  };
  keymap {
    compatible = "zmk,keymap";
    a { display-name = "BASE"; bindings = <&hml LALT A &tmux_term TERM 0 &lt TERM B &mt LSHFT C &kp D>; };
    b { display-name = "TERM"; bindings = <&trans>; };
    c { display-name = "ADJ"; bindings = <&trans>; };
  };
};
"#;

    #[test]
    fn parses_hold_taps_macros_conditional_layers() {
        let k = parse(CUSTOM).unwrap();
        assert_eq!(k.hold_taps.len(), 2);
        let h = k.hold_tap("hml").unwrap();
        assert_eq!(h.node, "home_row_mod_left");
        assert_eq!(h.display_name.as_deref(), Some("Home Row Mod (left)"));
        assert_eq!(
            (h.hold_behavior.as_str(), h.tap_behavior.as_str()),
            ("kp", "kp")
        );
        let t = k.hold_tap("tmux_term").unwrap();
        assert_eq!(
            (t.hold_behavior.as_str(), t.tap_behavior.as_str()),
            ("mo", "tmux_prefix")
        );
        assert_eq!(t.display_name, None);
        let cells: Vec<_> = k
            .macros
            .iter()
            .map(|m| (m.label.as_str(), m.binding_cells))
            .collect();
        assert_eq!(cells, [("tmux_prefix", 0), ("tmx", 1), ("ldr2", 2)]);
        assert_eq!(k.macros[1].display_name.as_deref(), Some("tmux"));
        assert_eq!(k.macros[1].node, "tmux_cmd");
        assert_eq!(k.conditional_layers.len(), 1);
        assert_eq!(k.conditional_layers[0].if_layers, ["BASE", "TERM"]);
        assert_eq!(k.conditional_layers[0].then_layer, "2");
        assert_eq!(k.conditional_requirements(2), Some(vec![0, 1]));
        assert_eq!(k.conditional_requirements(1), None);
    }

    #[test]
    fn resolves_custom_hold_taps() {
        let k = parse(CUSTOM).unwrap();
        let b = &k.layers[0].bindings;
        assert!(k.is_hold_tap(&b[0]) && k.is_hold_tap(&b[1]) && k.is_hold_tap(&b[2]));
        assert!(!k.is_hold_tap(&b[4]));
        assert_eq!(k.tap_of(&b[0]), Some(Action::Key("A".into())));
        assert_eq!(k.hold_of(&b[0]), Some(Action::Modifier("LALT".into())));
        assert_eq!(k.tap_key(&b[0]).as_deref(), Some("A"));
        assert_eq!(k.hold_of(&b[1]), Some(Action::Layer("TERM".into())));
        assert_eq!(k.hold_layer(&b[1]), Some(1));
        assert_eq!(
            k.tap_of(&b[1]),
            Some(Action::Behavior("tmux_prefix".into()))
        );
        assert_eq!(k.tap_key(&b[1]), None);
        // built-ins keep working
        assert_eq!(k.hold_layer(&b[2]), Some(1));
        assert_eq!(k.tap_key(&b[2]).as_deref(), Some("B"));
        assert_eq!(k.hold_of(&b[3]), Some(Action::Modifier("LSHFT".into())));
        assert_eq!(k.tap_of(&b[4]), Some(Action::Key("D".into())));
        assert_eq!(k.hold_of(&b[4]), None);
        // old Binding API unchanged
        assert!(b[2].is_hold_tap() && !b[0].is_hold_tap());
        assert_eq!(b[0].tap(), None);
    }

    #[test]
    fn behavior_labels() {
        let l = |s: &str| behavior_label(&Binding::parse(s).unwrap());
        assert_eq!(l("&tmx Z").as_deref(), Some("zoom"));
        assert_eq!(l("&tmx PRCNT").as_deref(), Some("spl|"));
        assert_eq!(l("&tmx F9").as_deref(), Some("t:f9"));
        assert_eq!(l("&ldr E").as_deref(), Some("␣e"));
        assert_eq!(l("&ldr SPACE").as_deref(), Some("␣␣"));
        assert_eq!(l("&ldr2 B D").as_deref(), Some("␣bd"));
        assert_eq!(l("&dictate").as_deref(), Some("Dict"));
        assert_eq!(l("&caps_word").as_deref(), Some("CapsW"));
        assert_eq!(l("&bt BT_SEL 3").as_deref(), Some("BT 3"));
        assert_eq!(l("&bt BT_CLR").as_deref(), Some("BTclr"));
        assert_eq!(l("&out OUT_TOG").as_deref(), Some("Out"));
        assert_eq!(l("&bootloader").as_deref(), Some("Boot"));
        assert_eq!(l("&kp A"), None);
    }

    #[test]
    fn garbage_does_not_panic() {
        assert!(parse("/ { keymap {").is_err());
        assert!(parse("}").is_err());
        assert!(parse("").is_ok());
    }
}
