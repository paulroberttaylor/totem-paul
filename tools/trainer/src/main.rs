use anyhow::Result;
use clap::Parser;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use totem_trainer::app::{App, Input};
use totem_trainer::{load_keymap, picture, resolve_keymap_path, stats, ui};

/// Typing trainer for the Totem keyboard.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Path to the ZMK keymap (default: config/totem.keymap, searched upwards from here)
    #[arg(short, long, value_name = "PATH")]
    keymap: Option<PathBuf>,

    /// Keymap path (same as --keymap; kept for compatibility with the Go version)
    #[arg(value_name = "KEYMAP", conflicts_with = "keymap")]
    keymap_arg: Option<PathBuf>,

    /// Print a picture of every layer (or just --layer) to stdout and exit
    #[arg(long, hide = true)]
    render_layers: bool,

    /// With --render-layers: only this layer (name or index)
    #[arg(long, hide = true, value_name = "LAYER")]
    layer: Option<String>,

    /// Print the typing screen for this exercise text and exit
    #[arg(long, hide = true, value_name = "TEXT")]
    render_typing: Option<String>,

    /// With --render-typing: number of characters already typed
    #[arg(long, hide = true, default_value_t = 0)]
    typed: usize,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let path = resolve_keymap_path(cli.keymap.or(cli.keymap_arg))?;
    let km = load_keymap(&path)?;

    if cli.render_layers {
        render_layers(&km, cli.layer.as_deref());
        return Ok(());
    }
    if let Some(text) = cli.render_typing {
        render_typing(km, &text, cli.typed);
        return Ok(());
    }
    run(App::new(km, stats::config_dir()))
}

fn render_layers(km: &zmk_keymap::Keymap, only: Option<&str>) {
    let key_w = picture::WIDE_KEY;
    for (i, layer) in km.layers.iter().enumerate() {
        let name = totem_trainer::keyinfo::layer_name(km, i);
        if let Some(sel) = only
            && !(name.eq_ignore_ascii_case(sel) || sel == i.to_string())
        {
            continue;
        }
        let mut marks = picture::Marks::default();
        let mut head = format!("== {name} (layer {i}) ==");
        match totem_trainer::keyinfo::reach(km, i) {
            totem_trainer::keyinfo::Reach::Hold(p) => {
                marks.hold.push((p, name.clone()));
                head.push_str(&format!(" hold position {p} on BASE"));
            }
            totem_trainer::keyinfo::Reach::Chord(ps) => {
                for p in &ps {
                    let held = totem_trainer::keyinfo::hold_layer_name(km, *p)
                        .unwrap_or_else(|| name.clone());
                    marks.hold.push((*p, held));
                }
                let list: Vec<String> = ps.iter().map(|p| p.to_string()).collect();
                head.push_str(&format!(
                    " hold positions {} together on BASE (conditional layer)",
                    list.join(" + ")
                ));
            }
            _ => {}
        }
        let _ = layer;
        println!("{head}");
        println!("{}\n", picture::layer_to_text(km, i, &marks, key_w));
    }
}

fn render_typing(km: zmk_keymap::Keymap, text: &str, typed: usize) {
    let dir = std::env::temp_dir().join("totem-trainer-render");
    let mut app = App::new(km, dir);
    app.typing = totem_trainer::app::Typing::new(text, "debug");
    app.screen = totem_trainer::app::Screen::Typing;
    let now = Instant::now();
    for c in text.chars().take(typed) {
        app.handle(Input::Char(c), now);
    }
    println!("{}", ui::render_to_string(&app, 100, 30, now));
}

fn map_key(code: KeyCode, mods: KeyModifiers) -> Option<Input> {
    if mods.contains(KeyModifiers::CONTROL) {
        return matches!(code, KeyCode::Char('c')).then_some(Input::CtrlC);
    }
    Some(match code {
        KeyCode::Char(c) => Input::Char(c),
        KeyCode::Enter => Input::Enter,
        KeyCode::Tab => Input::Tab,
        KeyCode::BackTab => Input::BackTab,
        KeyCode::Backspace => Input::Backspace,
        KeyCode::Esc => Input::Esc,
        KeyCode::Up => Input::Up,
        KeyCode::Down => Input::Down,
        KeyCode::Left => Input::Left,
        KeyCode::Right => Input::Right,
        _ => return None,
    })
}

fn run(mut app: App) -> Result<()> {
    // `init` enters the alternate screen and installs a panic hook that restores the
    // terminal; `restore` below covers normal exit and errors.
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, &mut app);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<()> {
    while !app.quit {
        terminal.draw(|f| ui::render(app, f, Instant::now()))?;
        // Wake periodically so the live WPM keeps ticking while typing.
        if event::poll(Duration::from_millis(250))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
            && let Some(input) = map_key(k.code, k.modifiers)
        {
            app.handle(input, Instant::now());
        }
    }
    Ok(())
}
