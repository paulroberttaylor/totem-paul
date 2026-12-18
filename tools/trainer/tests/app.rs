//! UI state machine and rendering, without a terminal.

mod common;

use chrono::{Local, NaiveDate, TimeZone};
use common::keymap;
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::time::{Duration, Instant};
use totem_trainer::app::{
    App, Input, MENU_ITEMS, Screen, StatsTab, Typing, current_streak, heat_level, heatmap_start,
};
use totem_trainer::lesson::Stage;
use totem_trainer::stats::{History, KeyRecord, SessionRecord};
use totem_trainer::ui;

fn app(dir: &tempfile::TempDir) -> App {
    App::with_rng(keymap(), dir.path().to_path_buf(), StdRng::seed_from_u64(1))
}

fn snippet_stage(snippet: &str) -> Stage {
    Stage {
        name: "snip".into(),
        keys: vec!["a".into()],
        snippets: vec![snippet.into()],
        ..Stage::default()
    }
}

fn type_str(app: &mut App, s: &str, t0: Instant, step_ms: u64) {
    for (i, c) in s.chars().enumerate() {
        app.handle(
            Input::Char(c),
            t0 + Duration::from_millis(step_ms * (i as u64 + 1)),
        );
    }
}

// -- menu --------------------------------------------------------------------

#[test]
fn menu_navigation_clamps_and_uses_colemak_keys() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    assert_eq!(a.screen, Screen::Menu);
    a.handle(Input::Char('e'), now); // up at the top: stays
    assert_eq!(a.menu.cursor, 0);
    a.handle(Input::Char('n'), now);
    a.handle(Input::Down, now);
    a.handle(Input::Char('j'), now);
    assert_eq!(a.menu.cursor, 3);
    a.handle(Input::Char('n'), now); // past the end: clamps
    assert_eq!(a.menu.cursor, MENU_ITEMS.len() - 1);
    a.handle(Input::Up, now);
    a.handle(Input::Char('k'), now);
    assert_eq!(a.menu.cursor, 1);
}

#[test]
fn menu_items_open_screens() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    a.handle(Input::Enter, now);
    assert_eq!(a.screen, Screen::Picker);
    a.handle(Input::Esc, now);
    assert_eq!((a.screen, a.menu.cursor), (Screen::Menu, 0));

    a.handle(Input::Char('n'), now);
    a.handle(Input::Enter, now);
    assert_eq!(a.screen, Screen::Layers);
    a.handle(Input::Char('q'), now);
    assert_eq!(a.screen, Screen::Menu);

    a.handle(Input::Char('n'), now);
    a.handle(Input::Char('n'), now);
    a.handle(Input::Enter, now);
    assert_eq!(a.screen, Screen::Stats);
    a.handle(Input::Esc, now);

    a.menu.cursor = 3;
    a.handle(Input::Enter, now);
    assert!(a.quit);
}

#[test]
fn q_and_ctrl_c_quit() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.handle(Input::Char('q'), Instant::now());
    assert!(a.quit);

    let mut b = app(&d);
    b.screen = Screen::Typing;
    b.handle(Input::CtrlC, Instant::now());
    assert!(b.quit);
}

#[test]
fn picker_navigates_and_starts_selected_stage() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    a.handle(Input::Enter, now); // Practice
    assert_eq!(a.picker.stages.len(), 9); // 7 built in + 2 Apex
    a.handle(Input::Char('n'), now);
    a.handle(Input::Char('n'), now);
    assert_eq!(a.picker.cursor, 2);
    a.handle(Input::Char('e'), now);
    assert_eq!(a.picker.cursor, 1);
    a.handle(Input::Enter, now);
    assert_eq!(a.screen, Screen::Typing);
    assert_eq!(a.typing.stage, "top_row");
    assert!(!a.typing.exercise.is_empty());
}

#[test]
fn picker_cursor_clamps() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    a.screen = Screen::Picker;
    for _ in 0..50 {
        a.handle(Input::Down, now);
    }
    assert_eq!(a.picker.cursor, a.picker.stages.len() - 1);
}

// -- typing ------------------------------------------------------------------

#[test]
fn typing_correct_and_incorrect_characters() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("abc"));
    let t0 = Instant::now();

    a.handle(Input::Char('a'), t0);
    assert_eq!(a.typing.pos, 1);
    assert_eq!(a.typing.correct, [true]);
    assert_eq!(a.typing.session.correct, 1);

    a.handle(Input::Char('x'), t0 + Duration::from_millis(250));
    assert_eq!(a.typing.pos, 2);
    assert_eq!(a.typing.correct, [true, false]);
    assert_eq!(a.typing.session.total_chars, 2);
    assert_eq!(a.typing.session.correct, 1);
    // The miss is charged to the expected key, with its latency.
    let b = &a.typing.session.per_key["b"];
    assert_eq!((b.hits, b.misses, b.total_ms as u64), (0, 1, 250));
    assert_eq!(a.typing.last_typed, Some('x'));
    assert_eq!(a.screen, Screen::Typing);
}

#[test]
fn backspace_steps_back_without_erasing_stats() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("abc"));
    let t0 = Instant::now();
    a.handle(Input::Backspace, t0); // nothing to delete
    assert_eq!(a.typing.pos, 0);
    type_str(&mut a, "ax", t0, 100);
    a.handle(Input::Backspace, t0 + Duration::from_secs(1));
    assert_eq!(
        (a.typing.pos, a.typing.input.len(), a.typing.correct.len()),
        (1, 1, 1)
    );
    // Like the Go app, the attempted miss stays in the session statistics.
    assert_eq!(a.typing.session.total_chars, 2);
    type_str(&mut a, "b", t0 + Duration::from_secs(2), 100);
    assert_eq!(a.typing.correct, [true, true]);
}

#[test]
fn whitespace_keys_type_space_tab_enter() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("a b\tc\nd"));
    let t0 = Instant::now();
    a.handle(Input::Char('a'), t0);
    a.handle(Input::Char(' '), t0);
    a.handle(Input::Char('b'), t0);
    a.handle(Input::Tab, t0);
    a.handle(Input::Char('c'), t0);
    a.handle(Input::Enter, t0);
    assert!(
        a.typing.correct.iter().all(|c| *c),
        "{:?}",
        a.typing.correct
    );
    assert_eq!(a.typing.pos, 6);
}

#[test]
fn non_character_keys_are_ignored_while_typing() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("ab"));
    for i in [
        Input::Up,
        Input::Down,
        Input::Left,
        Input::Right,
        Input::BackTab,
    ] {
        a.handle(i, Instant::now());
    }
    assert_eq!(a.typing.pos, 0);
    assert!(a.typing.start.is_none());
}

#[test]
fn escape_leaves_the_exercise() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("ab"));
    a.handle(Input::Esc, Instant::now());
    assert_eq!(a.screen, Screen::Menu);
    assert!(
        !History::new(d.path().join("history.jsonl"))
            .load()
            .unwrap()
            .iter()
            .any(|_| true)
    );
}

#[test]
fn finishing_goes_to_results_and_saves_history() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("ab ab"));
    let t0 = Instant::now();
    type_str(&mut a, "ab ax", t0, 1000); // 5 chars over 5 seconds, one miss

    assert_eq!(a.screen, Screen::Results);
    assert!(a.typing.done);
    let r = a.results.as_ref().unwrap();
    assert_eq!(r.stage, "snip");
    assert_eq!(r.session.total_chars, 5);
    assert_eq!(r.session.correct, 4);
    // The clock starts at the first key: 4 s between first and last key.
    assert_eq!(r.session.duration, Duration::from_secs(4));
    assert!((r.session.accuracy() - 0.8).abs() < 1e-9);
    assert_eq!(r.weakest(1)[0].0, "b");

    let recs = History::new(d.path().join("history.jsonl")).load().unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].stage, "snip");
    assert_eq!(recs[0].total_keys, 5);
    assert_eq!(recs[0].per_key["b"].misses, 1);
    assert_eq!(recs[0].per_key["a"].hits, 2);

    // Further keys are ignored on the results screen except for navigation.
    a.handle(Input::Char('z'), t0);
    assert_eq!(a.screen, Screen::Results);
}

#[test]
fn results_navigation() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("a"));
    a.handle(Input::Char('a'), Instant::now());
    assert_eq!(a.screen, Screen::Results);
    a.handle(Input::Char('p'), Instant::now());
    assert_eq!(a.screen, Screen::Picker);

    a.screen = Screen::Results;
    a.handle(Input::Enter, Instant::now());
    assert_eq!(a.screen, Screen::Picker);
    a.screen = Screen::Results;
    a.handle(Input::Esc, Instant::now());
    assert_eq!(a.screen, Screen::Menu);
}

#[test]
fn live_stats_follow_the_clock() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("abcdefghij"));
    let t0 = Instant::now();
    assert_eq!(a.typing.live_stats(t0), (0.0, 0.0));
    a.handle(Input::Char('a'), t0);
    a.handle(Input::Char('x'), t0 + Duration::from_secs(1));
    // 2 chars (0.4 words) in 6 s = 4 wpm, 1 of 2 correct.
    let (wpm, acc) = a.typing.live_stats(t0 + Duration::from_secs(6));
    assert!((wpm - 4.0).abs() < 1e-9, "{wpm}");
    assert!((acc - 50.0).abs() < 1e-9, "{acc}");
}

// -- layer selection for the next character -----------------------------------

#[test]
fn next_key_info_for_base_symbol_number_and_shift() {
    let km = keymap();
    let info = |text: &str| ui::next_key_info(&km, &Typing::new(text, "s"));

    let base = info("a");
    assert_eq!(base.layer, 0);
    assert_eq!(base.marks.next, Some(10));
    assert!(base.marks.hold.is_empty());

    let sym = info("@");
    assert_eq!(sym.layer, 3);
    assert_eq!(sym.marks.next, Some(0));
    assert_eq!(sym.marks.hold, [(35, "SYM".to_string())]);
    assert!(
        sym.title.contains("SYM") && sym.title.contains("hold Bspc"),
        "{}",
        sym.title
    );
    assert!(sym.title.contains("right inner thumb"), "{}", sym.title);

    let num = info("7");
    assert_eq!((num.layer, num.marks.next), (2, Some(6)));
    assert_eq!(num.marks.hold[0].0, 32);
    assert!(num.title.contains("left outer thumb"), "{}", num.title);

    let upper = info("A");
    assert_eq!((upper.layer, upper.marks.next), (0, Some(10)));
    // A is typed with the left hand, so the shift hold is on the right hand (N, pos 16).
    assert_eq!(upper.marks.hold, [(16, "⇧".to_string())]);

    let tilde = info("~");
    assert!(tilde.title.contains("combo f+p"), "{}", tilde.title);

    let done = ui::next_key_info(&km, &{
        let mut t = Typing::new("a", "s");
        t.pos = 1;
        t
    });
    assert_eq!((done.layer, done.marks.next), (0, None));
}

// -- layers screen -----------------------------------------------------------

#[test]
fn layers_screen_switching() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    a.screen = Screen::Layers;
    a.handle(Input::Right, now);
    assert_eq!(a.layers.layer, 1);
    a.handle(Input::Char('l'), now);
    a.handle(Input::Tab, now);
    assert_eq!(a.layers.layer, 3);
    a.handle(Input::Left, now);
    assert_eq!(a.layers.layer, 2);
    a.handle(Input::Char('5'), now);
    assert_eq!(a.layers.layer, 4);
    a.handle(Input::Char('8'), now);
    assert_eq!(a.layers.layer, 7);
    a.handle(Input::Right, now); // wraps
    assert_eq!(a.layers.layer, 0);
    a.handle(Input::Left, now);
    assert_eq!(a.layers.layer, 7);
    a.handle(Input::Char('9'), now); // out of range: ignored
    a.handle(Input::Char('0'), now);
    assert_eq!(a.layers.layer, 7);
    a.handle(Input::Char('1'), now);
    assert_eq!(a.layers.layer, 0);
    a.handle(Input::Esc, now);
    assert_eq!(a.screen, Screen::Menu);
}

// -- stats -------------------------------------------------------------------

fn rec(day: NaiveDate, key: &str, hits: u32, misses: u32) -> SessionRecord {
    let ts = Local
        .from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
        .unwrap();
    SessionRecord {
        timestamp: ts,
        stage: "home_row".into(),
        duration: 30.0,
        wpm: 40.0,
        accuracy: 0.9,
        total_keys: hits + misses,
        per_key: [(
            key.to_string(),
            KeyRecord {
                hits,
                misses,
                avg_ms: 100.0,
            },
        )]
        .into(),
    }
}

#[test]
fn streak_and_heat_levels() {
    let d = |n: u32| NaiveDate::from_ymd_opt(2026, 3, n).unwrap();
    let recs = vec![
        rec(d(8), "a", 1, 0),
        rec(d(9), "a", 1, 0),
        rec(d(10), "a", 1, 0),
        rec(d(5), "a", 1, 0),
    ];
    assert_eq!(current_streak(&recs, d(10)), 3);
    assert_eq!(current_streak(&recs, d(11)), 3); // yesterday counts
    assert_eq!(current_streak(&recs, d(12)), 0);
    assert_eq!(current_streak(&[], d(12)), 0);

    assert_eq!(heat_level(0, 5), 0);
    assert_eq!(heat_level(1, 5), 1);
    assert_eq!(heat_level(1, 1), 1);
    assert_eq!(heat_level(2, 10), 2);
    assert_eq!(heat_level(5, 10), 3);
    assert_eq!(heat_level(9, 10), 4);
}

#[test]
fn heatmap_grid_starts_on_monday_and_ends_on_sunday() {
    use chrono::{Datelike, Duration as D, Weekday};
    for n in 1..=7 {
        let today = NaiveDate::from_ymd_opt(2026, 3, n).unwrap();
        let start = heatmap_start(today, 20);
        assert_eq!(start.weekday(), Weekday::Mon);
        let end = start + D::days(139);
        assert_eq!(end.weekday(), Weekday::Sun);
        assert!(end >= today && end - today < D::days(7));
    }
}

#[test]
fn stats_screen_loads_history_and_renders() {
    let d = tempfile::tempdir().unwrap();
    let h = History::new(d.path().join("history.jsonl"));
    let today = Local::now().date_naive();
    h.append(&rec(today, "a", 9, 1)).unwrap();
    h.append(&rec(today, "r", 3, 7)).unwrap();

    let mut a = app(&d);
    let now = Instant::now();
    a.menu.cursor = 2;
    a.handle(Input::Enter, now);
    assert_eq!(a.screen, Screen::Stats);
    assert_eq!(a.stats.records.len(), 2);

    let text = ui::render_to_string(&a, 100, 40, now);
    assert!(text.contains("Session History"), "{text}");
    assert!(text.contains("Practice Activity"), "{text}");
    assert!(text.contains("2 sessions total"), "{text}");
    assert!(text.contains("Rolling avg (last 2)"), "{text}");
    assert!(text.contains("home_row"), "{text}");

    a.handle(Input::Tab, now);
    assert_eq!(a.stats.tab, StatsTab::Keys);
    a.handle(Input::Right, now);
    assert_eq!(a.stats.layer, 1);
    a.handle(Input::Left, now);
    let text = ui::render_to_string(&a, 100, 40, now);
    assert!(text.contains("Layer: BASE"), "{text}");

    let totals = a.stats.key_totals();
    assert_eq!(totals["a"], (9, 1));
    let marks = ui::accuracy_marks(&a.keymap, 0, &a.stats);
    // 'a' at 90% is yellow, 'r' at 30% is red; unseen keys have no heat.
    assert_eq!(marks.heat[&10], ratatui::style::Color::Yellow);
    assert_eq!(marks.heat[&11], ratatui::style::Color::Red);
    assert!(!marks.heat.contains_key(&0));
}

#[test]
fn stats_screen_with_no_history() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.screen = Screen::Stats;
    let text = ui::render_to_string(&a, 80, 24, Instant::now());
    assert!(text.contains("No sessions recorded yet."), "{text}");
}

// -- rendering snapshots (TestBackend) -----------------------------------------

#[test]
fn menu_renders() {
    let d = tempfile::tempdir().unwrap();
    let a = app(&d);
    let text = ui::render_to_string(&a, 60, 14, Instant::now());
    for want in [
        "Totem Trainer",
        "> Practice",
        "Layers",
        "Stats",
        "Quit",
        "n/e: navigate",
    ] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
}

#[test]
fn picker_renders_pack_header_and_scrolls() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.screen = Screen::Picker;
    let text = ui::render_to_string(&a, 80, 30, Instant::now());
    assert!(
        text.contains("Select a Lesson") && text.contains("── Apex ──"),
        "{text}"
    );
    assert!(text.contains("> home_row [a r s t g m n e i o]"), "{text}");

    // In a short terminal the list scrolls to keep the cursor visible.
    a.picker.cursor = 8;
    let text = ui::render_to_string(&a, 80, 8, Instant::now());
    assert!(text.contains("> snippets"), "{text}");
}

#[test]
fn typing_screen_for_a_base_key() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("art"));
    let now = Instant::now();
    a.handle(Input::Char('a'), now);
    let text = ui::render_to_string(&a, 100, 30, now + Duration::from_secs(1));
    for want in [
        "art",
        "[1/3]",
        "esc: quit",
        "BASE",
        "│  r  │",
        "NUM",
        "SYM",
        "TMUX",
    ] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
}

#[test]
fn typing_screen_switches_to_sym_with_hold_hint() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("a@"));
    let now = Instant::now();
    a.handle(Input::Char('a'), now);
    let text = ui::render_to_string(&a, 100, 30, now + Duration::from_secs(1));
    assert!(
        text.contains("SYM · hold Bspc (right inner thumb)"),
        "{text}"
    );
    assert!(
        text.contains("│  @  │") && text.contains("│  #  │"),
        "{text}"
    );
    assert!(text.contains("hold"), "{text}");
    assert!(
        !text.contains("│  q  │"),
        "should show the SYM layer, not BASE\n{text}"
    );
}

#[test]
fn typing_screen_styles_next_key_hold_key_and_last_key() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;
    use totem_trainer::picture::{HIT_COLOR, HOLD_COLOR, NEXT_COLOR};

    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("@"));
    let now = Instant::now();
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| ui::render(&a, f, now)).unwrap();
    let buf = term.backend().buffer();
    let find = |sym: &str| -> Vec<Color> {
        buf.content
            .iter()
            .filter(|c| c.symbol() == sym)
            .map(|c| c.fg)
            .collect()
    };
    assert!(
        find("@").contains(&NEXT_COLOR),
        "next key '@' is highlighted"
    );
    assert!(find("╭").contains(&NEXT_COLOR) && find("╭").contains(&HOLD_COLOR));
    assert!(!find("╭").contains(&HIT_COLOR));

    // After typing '#' the next key is '@' and the last-pressed '#' is green.
    let mut b = app(&d);
    b.start_lesson(&snippet_stage("#@"));
    b.handle(Input::Char('#'), now);
    term.draw(|f| ui::render(&b, f, now)).unwrap();
    let buf = term.backend().buffer();
    let fg = |sym: &str| -> Vec<Color> {
        buf.content
            .iter()
            .filter(|c| c.symbol() == sym)
            .map(|c| c.fg)
            .collect()
    };
    assert!(fg("#").contains(&HIT_COLOR), "last key '#' is green");
    assert!(fg("@").contains(&NEXT_COLOR), "next key '@' is blue");
}

#[test]
fn typing_screen_for_uppercase_shows_shift_hint() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("Ab"));
    let text = ui::render_to_string(&a, 100, 30, Instant::now());
    assert!(text.contains("⇧ hold n"), "{text}");
}

#[test]
fn typing_screen_uses_narrow_keys_in_a_narrow_terminal() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("art"));
    let text = ui::render_to_string(&a, 84, 28, Instant::now());
    assert!(text.contains("│ r  │"), "6-wide keys expected\n{text}");
    assert!(text.lines().all(|l| l.chars().count() <= 84));
}

#[test]
fn tiny_terminals_do_not_panic() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    let now = Instant::now();
    a.start_lesson(&snippet_stage("a@"));
    for screen in [
        Screen::Menu,
        Screen::Picker,
        Screen::Typing,
        Screen::Results,
        Screen::Stats,
        Screen::Layers,
    ] {
        a.screen = screen;
        for (w, h) in [(1, 1), (10, 3), (40, 10), (200, 60)] {
            let _ = ui::render_to_string(&a, w, h, now);
        }
    }
}

#[test]
fn results_screen_renders() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.start_lesson(&snippet_stage("a b"));
    type_str(&mut a, "axb", Instant::now(), 500);
    assert_eq!(a.screen, Screen::Results);
    let text = ui::render_to_string(&a, 80, 24, Instant::now());
    for want in [
        "Results",
        "Stage:     snip",
        "Accuracy:  66.7%",
        "Total keys: 3",
        "Weakest keys:",
        "space: 0%",
        "enter/p: practice again",
    ] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
}

#[test]
fn layers_screen_term_and_adjust_reach() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.screen = Screen::Layers;
    let now = Instant::now();
    a.handle(Input::Char('7'), now);
    let term = ui::render_to_string(&a, 100, 36, now);
    assert!(term.contains("[7 TERM]"), "{term}");
    assert!(term.contains("Hold TMUX on BASE"), "{term}");
    assert!(term.contains("zoom") && term.contains("␣"), "{term}");
    a.handle(Input::Char('8'), now);
    let adj = ui::render_to_string(&a, 100, 36, now);
    assert!(adj.contains("Hold Tab + Bspc together on BASE"), "{adj}");
    assert!(adj.contains("BT 0") && adj.contains("Boot"), "{adj}");
}

#[test]
fn layers_screen_renders_every_layer() {
    let d = tempfile::tempdir().unwrap();
    let mut a = app(&d);
    a.screen = Screen::Layers;
    let now = Instant::now();
    let base = ui::render_to_string(&a, 100, 36, now);
    for want in [
        "Layers",
        "[1 BASE]",
        "2 NAV",
        "5 MOUSE",
        "Always active",
        "Combos",
        "f + p  →  ~",
        "x + c  →  _",
    ] {
        assert!(base.contains(want), "missing {want:?} in\n{base}");
    }
    a.handle(Input::Char('4'), now);
    let sym = ui::render_to_string(&a, 100, 36, now);
    assert!(
        sym.contains("[4 SYM]") && sym.contains("Hold Bspc on BASE (right inner thumb)"),
        "{sym}"
    );
    assert!(sym.contains("│  @  │"), "{sym}");
    a.handle(Input::Char('5'), now);
    let mouse = ui::render_to_string(&a, 100, 36, now);
    assert!(mouse.contains("Not reached by a hold key"), "{mouse}");
    assert!(mouse.contains("LClk"), "{mouse}");
}
