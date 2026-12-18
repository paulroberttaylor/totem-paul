//! Rendering of every screen with ratatui.

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate};
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::Instant;
use zmk_keymap::Keymap;
use zmk_layout::PhysicalLayout;

use crate::app::{
    App, MENU_ITEMS, Results, Screen, StatsTab, StatsView, Typing, current_streak, day_counts,
    heat_level, heatmap_start,
};
use crate::keyinfo::{self, layer_name};
use crate::labels::binding_label;
use crate::layout::{describe_position, totem_layout};
use crate::picture::{self, Marks};

const TITLE: Color = Color::Indexed(205);
const SELECTED: Color = Color::Indexed(170);
const HELP: Color = Color::Indexed(241);
const ACCENT: Color = Color::Indexed(75);
const PACK: Color = Color::Indexed(214);
const KEYS_PURPLE: Color = Color::Indexed(99);

fn title(s: &str) -> Line<'static> {
    Line::from(Span::styled(
        s.to_string(),
        Style::default().fg(TITLE).add_modifier(Modifier::BOLD),
    ))
}

fn help(s: &str) -> Line<'static> {
    Line::from(Span::styled(s.to_string(), Style::default().fg(HELP)))
}

/// A rectangle of `w` x `h` centred in `area` (clamped to it).
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn render_lines_centered(f: &mut Frame, area: Rect, lines: Vec<Line<'static>>) {
    let w = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let h = lines.len() as u16;
    f.render_widget(Paragraph::new(lines), centered(area, w, h));
}

/// Draw the whole app.
pub fn render(app: &App, f: &mut Frame, now: Instant) {
    let area = f.area();
    match app.screen {
        Screen::Menu => render_menu(app, f, area),
        Screen::Picker => render_picker(app, f, area),
        Screen::Typing => render_typing(app, f, area, now),
        Screen::Results => {
            if let Some(r) = &app.results {
                render_results(r, f, area);
            }
        }
        Screen::Stats => render_stats(app, f, area),
        Screen::Layers => render_layers(app, f, area),
    }
}

fn menu_line(selected: bool, text: &str) -> Line<'static> {
    if selected {
        Line::from(Span::styled(
            format!(" > {text}"),
            Style::default().fg(SELECTED).add_modifier(Modifier::BOLD),
        ))
    } else {
        Line::from(format!("   {text}"))
    }
}

fn render_menu(app: &App, f: &mut Frame, area: Rect) {
    let mut lines = vec![title("Totem Trainer"), Line::from("")];
    for (i, item) in MENU_ITEMS.iter().enumerate() {
        lines.push(menu_line(i == app.menu.cursor, item));
    }
    lines.push(Line::from(""));
    lines.push(help("n/e: navigate • enter: select • q: quit"));
    render_lines_centered(f, area, lines);
}

fn render_picker(app: &App, f: &mut Frame, area: Rect) {
    let mut lines = vec![title("Select a Lesson"), Line::from("")];
    let mut cursor_line = 0;
    let mut last_pack = "";
    for (i, stage) in app.picker.stages.iter().enumerate() {
        if stage.pack != last_pack && !stage.pack.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("── {} ──", stage.pack),
                Style::default().fg(PACK).add_modifier(Modifier::BOLD),
            )));
        }
        last_pack = &stage.pack;
        let mut preview = stage.keys.join(" ");
        if preview.chars().count() > 40 {
            preview = preview.chars().take(37).collect::<String>() + "...";
        }
        let selected = i == app.picker.cursor;
        if selected {
            cursor_line = lines.len();
        }
        let prefix = if selected { " > " } else { "   " };
        let name_style = if selected {
            Style::default().fg(SELECTED).add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        lines.push(Line::from(vec![
            Span::styled(prefix, name_style),
            Span::styled(stage.name.clone(), name_style),
            Span::styled(format!(" [{preview}]"), Style::default().fg(HELP)),
        ]));
    }
    // Scroll so the cursor stays visible when there are more stages than rows.
    let avail = usize::from(area.height).saturating_sub(3).max(1);
    let head: Vec<Line<'static>> = lines.drain(..2).collect();
    let cursor_line = cursor_line.saturating_sub(2);
    let skip = if lines.len() > avail {
        (cursor_line + 1).saturating_sub(avail)
    } else {
        0
    };
    let body: Vec<Line<'static>> = lines.into_iter().skip(skip).take(avail).collect();
    let mut out = head;
    out.extend(body);
    out.push(Line::from(""));
    out.push(help("n/e: navigate • enter: start • esc: back"));
    render_lines_centered(f, area, out);
}

fn exercise_char(c: char, typed_wrong: bool) -> String {
    match c {
        '\n' => "↵".into(),
        '\t' => "→".into(),
        ' ' if typed_wrong => "·".into(),
        c => c.to_string(),
    }
}

fn exercise_lines(t: &Typing, width: usize) -> Vec<Line<'static>> {
    // Word-wrap the exercise text by index so styling can follow each character.
    let mut rows: Vec<Vec<usize>> = vec![vec![]];
    let mut word: Vec<usize> = vec![];
    let flush = |rows: &mut Vec<Vec<usize>>, word: &mut Vec<usize>| {
        if word.is_empty() {
            return;
        }
        let cur = rows.last().map_or(0, Vec::len);
        if cur > 0 && cur + word.len() > width {
            rows.push(vec![]);
        }
        if let Some(r) = rows.last_mut() {
            r.append(word);
        }
    };
    for (i, &c) in t.exercise.iter().enumerate() {
        word.push(i);
        if c == ' ' || c == '\n' {
            flush(&mut rows, &mut word);
        }
    }
    flush(&mut rows, &mut word);

    rows.into_iter()
        .map(|row| {
            let spans: Vec<Span<'static>> = row
                .into_iter()
                .map(|i| {
                    let c = t.exercise[i];
                    if i < t.pos {
                        if t.correct[i] {
                            Span::styled(exercise_char(c, false), Style::default().fg(Color::Green))
                        } else {
                            Span::styled(exercise_char(c, true), Style::default().fg(Color::Red))
                        }
                    } else if i == t.pos {
                        Span::styled(
                            exercise_char(c, false),
                            Style::default().add_modifier(Modifier::REVERSED),
                        )
                    } else {
                        Span::styled(
                            exercise_char(c, false),
                            Style::default().fg(Color::Indexed(252)),
                        )
                    }
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// Everything the typing screen shows about where the next key is.
pub struct NextKey {
    pub layer: usize,
    pub marks: Marks,
    pub title: String,
}

/// Compute the picture marks and caption for the next character of a typing exercise.
pub fn next_key_info(km: &Keymap, typing: &Typing) -> NextKey {
    let mut marks = Marks::default();
    let Some(c) = typing.next_char() else {
        return NextKey {
            layer: 0,
            marks,
            title: layer_name(km, 0),
        };
    };
    let Some(loc) = keyinfo::locate(km, c) else {
        return NextKey {
            layer: 0,
            marks,
            title: format!("{} (not on this keymap)", layer_name(km, 0)),
        };
    };
    let geom = totem_layout(picture::WIDE_KEY);
    let mut caption = layer_name(km, loc.layer);
    let combo_only = loc.layer == 0
        && km.layers[0]
            .bindings
            .get(loc.pos)
            .and_then(|b| keyinfo::binding_char(km, b))
            .map(|x| x.to_ascii_lowercase())
            != Some(c.to_ascii_lowercase());
    if combo_only {
        for p in loc.combo.iter().flatten() {
            marks.combo.push(*p);
        }
        marks.next = None;
        caption.push_str(" · combo");
    } else {
        marks.next = Some(loc.pos);
    }
    if let Some(h) = loc.hold {
        marks.hold.push((h, layer_name(km, loc.layer)));
        let label = binding_label(&km.layers[0].bindings[h], km).tap;
        caption = format!(
            "{} · hold {} ({})",
            layer_name(km, loc.layer),
            label,
            describe_position(&geom, h)
        );
    }
    if loc.shift && loc.layer == 0 {
        let sh = keyinfo::shift_hold_keys(km);
        // Hold the Shift key on the opposite hand to the character.
        let char_hand = zmk_layout_hand(&geom, loc.pos);
        let pick: Vec<usize> = sh
            .iter()
            .copied()
            .filter(|p| zmk_layout_hand(&geom, *p) != char_hand)
            .collect();
        let pick = if pick.is_empty() { sh } else { pick };
        for p in &pick {
            marks.hold.push((*p, "⇧".into()));
        }
        caption.push_str(" · ⇧ hold ");
        caption.push_str(
            &pick
                .iter()
                .map(|p| binding_label(&km.layers[0].bindings[*p], km).tap)
                .collect::<Vec<_>>()
                .join("/"),
        );
    }
    if let Some(combo) = &loc.combo
        && loc.layer != 0
        && !combo.is_empty()
    {
        let keys: Vec<String> = combo
            .iter()
            .filter_map(|p| km.layers[0].bindings.get(*p))
            .map(|b| binding_label(b, km).tap)
            .collect();
        caption.push_str(&format!(" · or combo {}", keys.join("+")));
    }
    NextKey {
        layer: loc.layer,
        marks,
        title: caption,
    }
}

fn zmk_layout_hand(geom: &PhysicalLayout, pos: usize) -> Option<zmk_layout::Hand> {
    geom.hand(pos)
}

fn render_typing(app: &App, f: &mut Frame, area: Rect, now: Instant) {
    let t = &app.typing;
    let km = &app.keymap;
    let key_w = picture::key_width_for(area.width);
    let (pic_w, pic_h) = picture::size(key_w);
    let content_w = pic_w.max(60).min(area.width);

    let text = exercise_lines(t, usize::from(content_w).saturating_sub(2).max(10));
    let (wpm, acc) = t.live_stats(now);
    let stats_line = Line::from(Span::styled(
        format!(
            "WPM: {wpm:.0}  Accuracy: {acc:.0}%  [{}/{}]",
            t.pos,
            t.exercise.len()
        ),
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ));

    let mut next = next_key_info(km, t);
    if let Some(c) = t.last_typed
        && let Some(p) = keyinfo::position_on_layer(km, next.layer, c)
        && next.marks.next != Some(p)
    {
        next.marks.last = Some(p);
    }

    let mut head = text;
    head.push(Line::from(""));
    head.push(stats_line);
    head.push(help("esc: quit"));
    head.push(Line::from(""));
    head.push(Line::from(Span::styled(
        next.title.clone(),
        Style::default()
            .fg(KEYS_PURPLE)
            .add_modifier(Modifier::BOLD),
    )));

    let total_h = head.len() as u16 + pic_h;
    let block = centered(area, content_w, total_h);
    let head_h = (head.len() as u16).min(block.height);
    let head_rect = Rect::new(block.x, block.y, block.width, head_h);
    f.render_widget(Paragraph::new(head), head_rect);

    let pic_area = Rect::new(
        block.x + (block.width.saturating_sub(pic_w)) / 2,
        block.y + head_h,
        pic_w.min(block.width),
        block.height.saturating_sub(head_h),
    );
    picture::draw_layer(f.buffer_mut(), pic_area, km, next.layer, &next.marks, key_w);
}

fn render_results(r: &Results, f: &mut Frame, area: Rect) {
    let s = &r.session;
    let mut lines = vec![
        title("Results"),
        Line::from(""),
        Line::from(format!("  Stage:     {}", r.stage)),
        Line::from(format!("  WPM:       {:.0}", s.wpm())),
        Line::from(format!("  Accuracy:  {:.1}%", s.accuracy() * 100.0)),
        Line::from(format!("  Duration:  {:.1}s", s.duration.as_secs_f64())),
        Line::from(format!("  Total keys: {}", s.total_chars)),
        Line::from(""),
        Line::from("  Weakest keys:"),
    ];
    for (key, acc) in r.weakest(5) {
        let pct = acc * 100.0;
        let display = if key == " " { "space".to_string() } else { key };
        let colour = if pct >= 95.0 {
            Color::Green
        } else if pct >= 85.0 {
            Color::Yellow
        } else {
            Color::Red
        };
        lines.push(Line::from(Span::styled(
            format!("    {display}: {pct:.0}%"),
            Style::default().fg(colour),
        )));
    }
    lines.push(Line::from(""));
    lines.push(help("enter/p: practice again • esc: menu"));
    render_lines_centered(f, area, lines);
}

// -- stats -------------------------------------------------------------------

const HEAT_NONE: Color = Color::Indexed(236);
fn heat_color(level: u8) -> Color {
    match level {
        0 => HEAT_NONE,
        1 => Color::Indexed(22),
        2 => Color::Indexed(28),
        3 => Color::Indexed(34),
        _ => Color::Indexed(46),
    }
}

fn heatmap_lines(v: &StatsView, today: NaiveDate) -> Vec<Line<'static>> {
    let counts = day_counts(&v.records);
    let max = counts.values().copied().max().unwrap_or(0);
    let weeks = 20i64;
    let start = heatmap_start(today, weeks);
    let gray = Style::default().fg(HELP);

    let mut month_spans = vec![Span::raw("       ")];
    let mut last_month = 0;
    let mut skip = 0;
    for w in 0..weeks {
        let day = start + ChronoDuration::days(w * 7);
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if day.month() != last_month {
            month_spans.push(Span::styled(day.format("%b").to_string(), gray));
            last_month = day.month();
            skip = 1; // "Jan" spans one and a half columns; swallow the next cell
            month_spans.push(Span::raw(" "));
        } else {
            month_spans.push(Span::raw("  "));
        }
    }

    let day_names = ["Mon", "   ", "Wed", "   ", "Fri", "   ", "Sun"];
    let mut rows: Vec<Vec<Span<'static>>> = day_names
        .iter()
        .map(|d| vec![Span::styled(format!("  {d:<4}"), gray)])
        .collect();
    for w in 0..weeks {
        for (d, row) in rows.iter_mut().enumerate() {
            let day = start + ChronoDuration::days(w * 7 + d as i64);
            if day > today {
                row.push(Span::raw("  "));
                continue;
            }
            let level = heat_level(counts.get(&day).copied().unwrap_or(0), max);
            row.push(Span::styled("█ ", Style::default().fg(heat_color(level))));
        }
    }

    let mut lines = vec![
        Line::from(Span::styled(
            "  Practice Activity",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(month_spans),
    ];
    lines.extend(rows.into_iter().map(Line::from));
    lines.push(Line::from(""));
    let streak = current_streak(&v.records, today);
    let mut summary = format!("  {} sessions total", v.records.len());
    if streak > 0 {
        summary.push_str(&format!("  •  {streak} day streak"));
    }
    lines.push(Line::from(summary));
    lines
}

fn recent_lines(v: &StatsView) -> Vec<Line<'static>> {
    let bold_accent = Style::default().fg(ACCENT).add_modifier(Modifier::BOLD);
    let mut lines = vec![Line::from(Span::styled(
        format!(
            "  {:<20} {:<14} {:>6} {:>8} {:>5}",
            "Timestamp", "Stage", "WPM", "Accuracy", "Keys"
        ),
        bold_accent,
    ))];
    let start = v.records.len().saturating_sub(10);
    let recent = &v.records[start..];
    for r in recent {
        let ts = r.timestamp.with_timezone(&Local).format("%Y-%m-%d %H:%M");
        lines.push(Line::from(format!(
            "  {:<20} {:<14} {:>6.0} {:>7.1}% {:>5}",
            ts.to_string(),
            r.stage,
            r.wpm,
            r.accuracy * 100.0,
            r.total_keys
        )));
    }
    if !recent.is_empty() {
        let n = recent.len() as f64;
        let wpm = recent.iter().map(|r| r.wpm).sum::<f64>() / n;
        let acc = recent.iter().map(|r| r.accuracy).sum::<f64>() / n * 100.0;
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  Rolling avg (last {}): WPM {wpm:.0}, Accuracy {acc:.1}%",
                recent.len()
            ),
            bold_accent,
        )));
    }
    lines
}

fn accuracy_color(acc: f64) -> Color {
    if acc >= 0.95 {
        Color::Green
    } else if acc >= 0.85 {
        Color::Yellow
    } else {
        Color::Red
    }
}

fn render_stats(app: &App, f: &mut Frame, area: Rect) {
    let v = &app.stats;
    let tabs = Line::from(vec![
        Span::raw("  "),
        tab_span("Activity", v.tab == StatsTab::Activity),
        Span::raw("  "),
        tab_span("Key accuracy", v.tab == StatsTab::Keys),
    ]);
    let mut lines = vec![title("Session History"), tabs, Line::from("")];
    if let Some(e) = &v.error {
        lines.push(Line::from(format!("  Error loading history: {e}")));
    } else if v.records.is_empty() {
        lines.push(Line::from("  No sessions recorded yet."));
    } else if v.tab == StatsTab::Activity {
        lines.extend(heatmap_lines(v, Local::now().date_naive()));
        lines.push(Line::from(""));
        lines.extend(recent_lines(v));
    } else {
        render_key_accuracy(app, f, area, lines);
        return;
    }
    lines.push(Line::from(""));
    lines.push(help("tab: key accuracy • esc: back"));
    render_lines_centered(f, area, lines);
}

fn tab_span(name: &str, active: bool) -> Span<'static> {
    if active {
        Span::styled(
            format!("[{name}]"),
            Style::default().fg(SELECTED).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(format!(" {name} "), Style::default().fg(HELP))
    }
}

/// Per-key accuracy heatmap drawn on the keymap picture.
pub fn accuracy_marks(km: &Keymap, layer: usize, v: &StatsView) -> Marks {
    let totals = v.key_totals();
    let mut marks = Marks::default();
    for (pos, c) in keyinfo::typeable_on_layer(km, layer) {
        let (hits, misses) = totals.get(&c.to_string()).copied().unwrap_or((0, 0));
        let total = hits + misses;
        if total > 0 {
            marks
                .heat
                .insert(pos, accuracy_color(f64::from(hits) / f64::from(total)));
        }
    }
    marks
}

fn render_key_accuracy(app: &App, f: &mut Frame, area: Rect, head: Vec<Line<'static>>) {
    let v = &app.stats;
    let km = &app.keymap;
    let key_w = picture::key_width_for(area.width);
    let (pic_w, pic_h) = picture::size(key_w);
    let marks = accuracy_marks(km, v.layer, v);

    let mut lines = head;
    lines.push(Line::from(Span::styled(
        format!(
            "  Layer: {}  (←/→ to switch)   green ≥95%  yellow ≥85%  red <85%  grey: no data",
            layer_name(km, v.layer)
        ),
        Style::default().fg(KEYS_PURPLE),
    )));
    lines.push(Line::from(""));
    let h = lines.len() as u16;
    let total_h = h + pic_h + 2;
    let w = pic_w.max(lines.iter().map(Line::width).max().unwrap_or(0) as u16);
    let block = centered(area, w, total_h);
    f.render_widget(
        Paragraph::new(lines),
        Rect::new(block.x, block.y, block.width, h.min(block.height)),
    );
    let pic = Rect::new(
        block.x + block.width.saturating_sub(pic_w) / 2,
        block.y + h,
        pic_w.min(block.width),
        block.height.saturating_sub(h),
    );
    picture::draw_layer(f.buffer_mut(), pic, km, v.layer, &marks, key_w);
    let help_y = block.y + h + pic_h + 1;
    if help_y < area.bottom() {
        f.render_widget(
            Paragraph::new(help("tab: activity • esc: back")).alignment(Alignment::Center),
            Rect::new(block.x, help_y, block.width, 1),
        );
    }
}

// -- layers ------------------------------------------------------------------

/// One-line summaries of every combo ("f+p → ~").
pub fn combo_lines(km: &Keymap) -> Vec<String> {
    km.combos
        .iter()
        .map(|c| {
            let keys: Vec<String> = c
                .key_positions
                .iter()
                .filter_map(|p| km.layers.first().and_then(|l| l.bindings.get(*p)))
                .map(|b| binding_label(b, km).tap)
                .collect();
            let out = binding_label(&c.binding, km);
            let out = if out.hold.is_empty() {
                out.tap
            } else {
                format!("{} {}", out.tap, out.hold)
            };
            format!("{}  →  {out}", keys.join(" + "))
        })
        .collect()
}

fn render_layers(app: &App, f: &mut Frame, area: Rect) {
    let km = &app.keymap;
    let cur = app.layers.layer.min(km.layers.len().saturating_sub(1));
    let key_w = picture::key_width_for(area.width);
    let (pic_w, pic_h) = picture::size(key_w);
    let geom = totem_layout(key_w);

    let mut tabs: Vec<Span<'static>> = vec![];
    for i in 0..km.layers.len() {
        let name = format!("{} {}", i + 1, layer_name(km, i));
        if i == cur {
            tabs.push(Span::styled(
                format!("[{name}]"),
                Style::default().fg(SELECTED).add_modifier(Modifier::BOLD),
            ));
        } else {
            tabs.push(Span::styled(format!(" {name} "), Style::default().fg(HELP)));
        }
        tabs.push(Span::raw(" "));
    }

    let reach_info = keyinfo::reach(km, cur);
    let reach = match &reach_info {
        keyinfo::Reach::Always => "Always active".to_string(),
        keyinfo::Reach::Hold(p) => format!(
            "Hold {} on BASE ({})",
            binding_label(&km.layers[0].bindings[*p], km).tap,
            describe_position(&geom, *p)
        ),
        keyinfo::Reach::Chord(ps) => format!(
            "Hold {} together on BASE ({}): a conditional layer",
            ps.iter()
                .map(|p| binding_label(&km.layers[0].bindings[*p], km).tap)
                .collect::<Vec<_>>()
                .join(" + "),
            ps.iter()
                .map(|p| describe_position(&geom, *p))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
        keyinfo::Reach::Other => "Not reached by a hold key (toggle / combo)".to_string(),
    };

    let mut marks = Marks::default();
    match &reach_info {
        keyinfo::Reach::Hold(p) => marks.hold.push((*p, layer_name(km, cur))),
        keyinfo::Reach::Chord(ps) => {
            for p in ps {
                let held = keyinfo::hold_layer_name(km, *p).unwrap_or_else(|| layer_name(km, cur));
                marks.hold.push((*p, held));
            }
        }
        _ => {}
    }

    let mut head: Vec<Line<'static>> = vec![
        title("Layers"),
        Line::from(tabs),
        Line::from(Span::styled(
            reach,
            Style::default()
                .fg(KEYS_PURPLE)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    let mut foot: Vec<Line<'static>> = vec![Line::from("")];
    if cur == 0 && !km.combos.is_empty() {
        foot.push(Line::from(Span::styled(
            "Combos (press together on BASE)",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )));
        for l in combo_lines(km) {
            foot.push(Line::from(format!("  {l}")));
        }
        foot.push(Line::from(""));
    }
    foot.push(help(
        "small text on a key's lower edge = hold • ▽ = falls through to BASE",
    ));
    foot.push(help("←/→ or 1-9: switch layer • esc: back"));

    let w = pic_w.max(
        head.iter()
            .chain(foot.iter())
            .map(Line::width)
            .max()
            .unwrap_or(0) as u16,
    );
    let total_h = head.len() as u16 + pic_h + foot.len() as u16;
    let block = centered(area, w, total_h);
    let head_h = head.len() as u16;
    let hr = Rect::new(block.x, block.y, block.width, head_h.min(block.height));
    f.render_widget(Paragraph::new(std::mem::take(&mut head)), hr);
    let pic = Rect::new(
        block.x + block.width.saturating_sub(pic_w) / 2,
        block.y + head_h,
        pic_w.min(block.width),
        pic_h.min(block.height.saturating_sub(head_h)),
    );
    picture::draw_layer(f.buffer_mut(), pic, km, cur, &marks, key_w);
    let foot_y = block.y + head_h + pic_h;
    if foot_y < area.bottom() {
        let fr = Rect::new(
            block.x,
            foot_y,
            block.width,
            (foot.len() as u16).min(area.bottom() - foot_y),
        );
        f.render_widget(Paragraph::new(foot), fr);
    }
}

/// Render the app into a plain-text screen of the given size (for tests and debugging).
pub fn render_to_string(app: &App, width: u16, height: u16, now: Instant) -> String {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut term = Terminal::new(TestBackend::new(width, height)).expect("test backend");
    term.draw(|f| render(app, f, now)).expect("draw");
    picture::buffer_to_text(term.backend().buffer())
}
