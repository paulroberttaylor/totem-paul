//! UI state and pure update functions (key event -> new state), independent of the terminal.

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate};
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;
use zmk_keymap::Keymap;

use crate::keyinfo::{self, Located};
use crate::lesson::{self, Stage};
use crate::stats::{self, History, KeyStats, Session, SessionRecord};

/// A key press, abstracted from the terminal library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Backspace,
    Esc,
    Up,
    Down,
    Left,
    Right,
    CtrlC,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Menu,
    Picker,
    Typing,
    Results,
    Stats,
    Layers,
}

pub const MENU_ITEMS: [&str; 4] = ["Practice", "Layers", "Stats", "Quit"];

#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub cursor: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Picker {
    pub cursor: usize,
    pub stages: Vec<Stage>,
}

/// An exercise in progress.
#[derive(Clone, Debug)]
pub struct Typing {
    pub exercise: Vec<char>,
    pub stage: String,
    pub input: Vec<char>,
    pub correct: Vec<bool>,
    pub pos: usize,
    pub session: Session,
    pub start: Option<Instant>,
    pub last_key: Option<Instant>,
    pub done: bool,
    /// The character most recently typed (for the green highlight).
    pub last_typed: Option<char>,
}

impl Typing {
    pub fn new(exercise: &str, stage: &str) -> Self {
        Typing {
            exercise: exercise.chars().collect(),
            stage: stage.to_string(),
            input: Vec::new(),
            correct: Vec::new(),
            pos: 0,
            session: Session::new(),
            start: None,
            last_key: None,
            done: false,
            last_typed: None,
        }
    }

    /// The character to type next, if any.
    pub fn next_char(&self) -> Option<char> {
        self.exercise.get(self.pos).copied()
    }

    /// Live (wpm, accuracy%) at time `now`.
    pub fn live_stats(&self, now: Instant) -> (f64, f64) {
        let (Some(start), true) = (self.start, self.pos > 0) else {
            return (0.0, 0.0);
        };
        let elapsed = if self.done {
            self.session.duration
        } else {
            now.saturating_duration_since(start)
        };
        let minutes = elapsed.as_secs_f64() / 60.0;
        let wpm = if minutes > 0.0 {
            (self.pos as f64 / 5.0) / minutes
        } else {
            0.0
        };
        let acc = f64::from(self.session.correct) / f64::from(self.session.total_chars) * 100.0;
        (wpm, acc)
    }

    fn backspace(&mut self) {
        if self.pos > 0 {
            self.pos -= 1;
            self.input.truncate(self.pos);
            self.correct.truncate(self.pos);
        }
    }

    /// Type one character. Returns true when the exercise just finished.
    fn type_char(&mut self, typed: char, now: Instant) -> bool {
        if self.start.is_none() {
            self.start = Some(now);
            self.last_key = Some(now);
        }
        let Some(&expected) = self.exercise.get(self.pos) else {
            return false;
        };
        let latency = now.saturating_duration_since(self.last_key.unwrap_or(now));
        self.last_key = Some(now);

        let ok = typed == expected;
        self.input.push(typed);
        self.correct.push(ok);
        self.last_typed = Some(typed);

        self.session.total_chars += 1;
        let ks: &mut KeyStats = self
            .session
            .per_key
            .entry(expected.to_string())
            .or_default();
        if ok {
            self.session.correct += 1;
            ks.record_hit(latency);
        } else {
            ks.record_miss(latency);
        }
        self.pos += 1;
        if self.pos >= self.exercise.len() {
            self.done = true;
            self.session.duration = now.saturating_duration_since(self.start.unwrap_or(now));
            return true;
        }
        false
    }
}

#[derive(Clone, Debug)]
pub struct Results {
    pub session: Session,
    pub stage: String,
}

impl Results {
    /// Keys sorted by ascending accuracy (ties by key for stable output).
    pub fn weakest(&self, limit: usize) -> Vec<(String, f64)> {
        let mut v: Vec<(String, f64)> = self
            .session
            .per_key
            .iter()
            .map(|(k, s)| (k.clone(), s.accuracy()))
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(limit);
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsTab {
    Activity,
    Keys,
}

#[derive(Clone, Debug)]
pub struct StatsView {
    pub records: Vec<SessionRecord>,
    pub error: Option<String>,
    pub tab: StatsTab,
    /// Layer shown on the per-key accuracy tab.
    pub layer: usize,
}

impl StatsView {
    pub fn load(history: &History) -> Self {
        match history.load() {
            Ok(records) => StatsView {
                records,
                error: None,
                tab: StatsTab::Activity,
                layer: 0,
            },
            Err(e) => StatsView {
                records: vec![],
                error: Some(e.to_string()),
                tab: StatsTab::Activity,
                layer: 0,
            },
        }
    }

    /// Aggregate (hits, misses) per typed character across all sessions.
    pub fn key_totals(&self) -> HashMap<String, (u32, u32)> {
        let mut m: HashMap<String, (u32, u32)> = HashMap::new();
        for r in &self.records {
            for (k, v) in &r.per_key {
                let e = m.entry(k.clone()).or_default();
                e.0 += v.hits;
                e.1 += v.misses;
            }
        }
        m
    }
}

#[derive(Clone, Debug, Default)]
pub struct LayersView {
    pub layer: usize,
}

pub struct App {
    pub keymap: Keymap,
    pub history: History,
    pub screen: Screen,
    pub menu: Menu,
    pub picker: Picker,
    pub typing: Typing,
    pub results: Option<Results>,
    pub stats: StatsView,
    pub layers: LayersView,
    pub quit: bool,
    rng: StdRng,
}

impl App {
    /// `config_dir` holds `history.jsonl` and `packs/`.
    pub fn new(keymap: Keymap, config_dir: PathBuf) -> Self {
        Self::with_rng(keymap, config_dir, StdRng::from_os_rng())
    }

    pub fn with_rng(keymap: Keymap, config_dir: PathBuf, rng: StdRng) -> Self {
        let history = History::new(stats::history_path(&config_dir));
        let (stages, _errs) = lesson::all_stages_with_packs(&stats::packs_dir(&config_dir));
        App {
            keymap,
            stats: StatsView::load(&history),
            history,
            screen: Screen::Menu,
            menu: Menu::default(),
            picker: Picker { cursor: 0, stages },
            typing: Typing::new("", ""),
            results: None,
            layers: LayersView::default(),
            quit: false,
            rng,
        }
    }

    pub fn go_menu(&mut self) {
        self.menu = Menu::default();
        self.screen = Screen::Menu;
    }

    /// Begin an exercise for `stage`.
    pub fn start_lesson(&mut self, stage: &Stage) {
        let exercise = lesson::exercise_for_stage(&mut self.rng, stage);
        self.typing = Typing::new(&exercise, &stage.name);
        self.screen = Screen::Typing;
    }

    /// Where the next character to type lives, for the keyboard picture.
    pub fn locate_next(&self) -> Option<Located> {
        self.typing
            .next_char()
            .and_then(|c| keyinfo::locate(&self.keymap, c))
    }

    /// Handle one key press at time `now`.
    pub fn handle(&mut self, input: Input, now: Instant) {
        if input == Input::CtrlC {
            self.quit = true;
            return;
        }
        match self.screen {
            Screen::Menu => self.handle_menu(input),
            Screen::Picker => self.handle_picker(input),
            Screen::Typing => self.handle_typing(input, now),
            Screen::Results => self.handle_results(input),
            Screen::Stats => self.handle_stats(input),
            Screen::Layers => self.handle_layers(input),
        }
    }

    fn handle_menu(&mut self, input: Input) {
        match input {
            Input::Char('j' | 'n') | Input::Down => {
                self.menu.cursor = (self.menu.cursor + 1).min(MENU_ITEMS.len() - 1);
            }
            Input::Char('k' | 'e') | Input::Up => {
                self.menu.cursor = self.menu.cursor.saturating_sub(1);
            }
            Input::Enter => match MENU_ITEMS[self.menu.cursor] {
                "Practice" => self.screen = Screen::Picker,
                "Layers" => {
                    self.layers = LayersView::default();
                    self.screen = Screen::Layers;
                }
                "Stats" => {
                    self.stats = StatsView::load(&self.history);
                    self.screen = Screen::Stats;
                }
                _ => self.quit = true,
            },
            Input::Char('q') => self.quit = true,
            _ => {}
        }
    }

    fn handle_picker(&mut self, input: Input) {
        let n = self.picker.stages.len();
        match input {
            Input::Char('j' | 'n') | Input::Down => {
                self.picker.cursor = (self.picker.cursor + 1).min(n.saturating_sub(1));
            }
            Input::Char('k' | 'e') | Input::Up => {
                self.picker.cursor = self.picker.cursor.saturating_sub(1);
            }
            Input::Enter => {
                if let Some(stage) = self.picker.stages.get(self.picker.cursor).cloned() {
                    self.start_lesson(&stage);
                }
            }
            Input::Esc | Input::Char('q') => self.go_menu(),
            _ => {}
        }
    }

    fn handle_typing(&mut self, input: Input, now: Instant) {
        if self.typing.done {
            return;
        }
        let typed = match input {
            Input::Backspace => {
                self.typing.backspace();
                return;
            }
            Input::Esc => {
                self.go_menu();
                return;
            }
            Input::Enter => '\n',
            Input::Tab => '\t',
            Input::Char(c) => c,
            _ => return,
        };
        if self.typing.type_char(typed, now) {
            self.finish_lesson();
        }
    }

    fn finish_lesson(&mut self) {
        let session = self.typing.session.clone();
        let stage = self.typing.stage.clone();
        let record = SessionRecord::from_session(&stage, &session, Local::now());
        // A failure to write history must not interrupt practice.
        let _ = self.history.append(&record);
        self.results = Some(Results { session, stage });
        self.screen = Screen::Results;
    }

    fn handle_results(&mut self, input: Input) {
        match input {
            Input::Enter | Input::Char('p') => self.screen = Screen::Picker,
            Input::Esc | Input::Char('q') => self.go_menu(),
            _ => {}
        }
    }

    fn handle_stats(&mut self, input: Input) {
        let layers = self.keymap.layers.len();
        match input {
            Input::Esc | Input::Char('q') => self.go_menu(),
            Input::Tab => {
                self.stats.tab = match self.stats.tab {
                    StatsTab::Activity => StatsTab::Keys,
                    StatsTab::Keys => StatsTab::Activity,
                };
            }
            Input::Right | Input::Char('l') if self.stats.tab == StatsTab::Keys => {
                self.stats.layer = (self.stats.layer + 1) % layers;
            }
            Input::Left | Input::Char('h') if self.stats.tab == StatsTab::Keys => {
                self.stats.layer = (self.stats.layer + layers - 1) % layers;
            }
            _ => {}
        }
    }

    fn handle_layers(&mut self, input: Input) {
        let n = self.keymap.layers.len();
        match input {
            Input::Esc | Input::Char('q') => self.go_menu(),
            Input::Right | Input::Char('l') | Input::Tab => {
                self.layers.layer = (self.layers.layer + 1) % n;
            }
            Input::Left | Input::Char('h') | Input::BackTab => {
                self.layers.layer = (self.layers.layer + n - 1) % n;
            }
            Input::Char(c) if c.is_ascii_digit() && c != '0' => {
                let idx = c as usize - '1' as usize;
                if idx < n {
                    self.layers.layer = idx;
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Activity heatmap helpers (pure, so they can be tested)
// ---------------------------------------------------------------------------

/// Sessions per local calendar day.
pub fn day_counts(records: &[SessionRecord]) -> HashMap<NaiveDate, u32> {
    let mut m = HashMap::new();
    for r in records {
        *m.entry(r.timestamp.with_timezone(&Local).date_naive())
            .or_insert(0) += 1;
    }
    m
}

/// Heat level 0..=4 for a day's session count relative to the busiest day.
pub fn heat_level(count: u32, max: u32) -> u8 {
    if count == 0 {
        0
    } else if max <= 1 || count == 1 {
        1
    } else {
        let ratio = f64::from(count) / f64::from(max);
        if ratio < 0.33 {
            2
        } else if ratio < 0.66 {
            3
        } else {
            4
        }
    }
}

/// Consecutive days with sessions, ending today or yesterday.
pub fn current_streak(records: &[SessionRecord], today: NaiveDate) -> u32 {
    let days: HashSet<NaiveDate> = day_counts(records).into_keys().collect();
    let mut check = if days.contains(&today) {
        today
    } else if days.contains(&(today - ChronoDuration::days(1))) {
        today - ChronoDuration::days(1)
    } else {
        return 0;
    };
    let mut streak = 0;
    while days.contains(&check) {
        streak += 1;
        check -= ChronoDuration::days(1);
    }
    streak
}

/// First day (a Monday) of a `weeks`-week grid ending on the Sunday on or after `today`.
pub fn heatmap_start(today: NaiveDate, weeks: i64) -> NaiveDate {
    let to_sunday = 6 - i64::from(today.weekday().num_days_from_monday());
    let end = today + ChronoDuration::days(to_sunday);
    end - ChronoDuration::days(weeks * 7 - 1)
}
