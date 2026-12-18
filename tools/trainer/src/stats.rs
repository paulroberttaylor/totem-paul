//! Session statistics and persistence (same files and JSON as the Go trainer).

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Live per-key performance during a session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyStats {
    pub hits: u32,
    pub misses: u32,
    pub total_ms: f64,
}

impl KeyStats {
    pub fn record_hit(&mut self, latency: Duration) {
        self.hits += 1;
        self.total_ms += latency.as_millis() as f64;
    }

    pub fn record_miss(&mut self, latency: Duration) {
        self.misses += 1;
        self.total_ms += latency.as_millis() as f64;
    }

    pub fn accuracy(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            f64::from(self.hits) / f64::from(total)
        }
    }

    pub fn avg_latency(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            self.total_ms / f64::from(total)
        }
    }
}

/// Live session state.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub total_chars: u32,
    pub correct: u32,
    pub duration: Duration,
    pub per_key: HashMap<String, KeyStats>,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn wpm(&self) -> f64 {
        let minutes = self.duration.as_secs_f64() / 60.0;
        if minutes == 0.0 {
            0.0
        } else {
            (f64::from(self.total_chars) / 5.0) / minutes
        }
    }

    pub fn accuracy(&self) -> f64 {
        if self.total_chars == 0 {
            0.0
        } else {
            f64::from(self.correct) / f64::from(self.total_chars)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeyRecord {
    #[serde(default)]
    pub hits: u32,
    #[serde(default)]
    pub misses: u32,
    #[serde(default)]
    pub avg_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub timestamp: DateTime<Local>,
    #[serde(default)]
    pub stage: String,
    #[serde(rename = "duration_secs", default)]
    pub duration: f64,
    #[serde(default)]
    pub wpm: f64,
    #[serde(default)]
    pub accuracy: f64,
    #[serde(default)]
    pub total_keys: u32,
    #[serde(default, deserialize_with = "null_as_default")]
    pub per_key: HashMap<String, KeyRecord>,
}

/// Go writes `null` for empty maps; accept it.
fn null_as_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

impl SessionRecord {
    /// Summarise a finished session.
    pub fn from_session(stage: &str, s: &Session, timestamp: DateTime<Local>) -> Self {
        SessionRecord {
            timestamp,
            stage: stage.to_string(),
            duration: s.duration.as_secs_f64(),
            wpm: s.wpm(),
            accuracy: s.accuracy(),
            total_keys: s.total_chars,
            per_key: s
                .per_key
                .iter()
                .map(|(k, ks)| {
                    (
                        k.clone(),
                        KeyRecord {
                            hits: ks.hits,
                            misses: ks.misses,
                            avg_ms: ks.avg_latency(),
                        },
                    )
                })
                .collect(),
        }
    }
}

/// Append-only JSON-lines session log.
#[derive(Clone, Debug)]
pub struct History {
    path: PathBuf,
}

impl History {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        History { path: path.into() }
    }

    pub fn append(&self, record: &SessionRecord) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut line = serde_json::to_string(record).map_err(std::io::Error::other)?;
        line.push('\n');
        f.write_all(line.as_bytes())
    }

    /// Load all records; a missing file is empty and corrupt lines are skipped.
    pub fn load(&self) -> std::io::Result<Vec<SessionRecord>> {
        let data = match std::fs::read_to_string(&self.path) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        Ok(data
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect())
    }
}

/// Cumulative state across sessions (`progress.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    #[serde(skip)]
    path: PathBuf,
    #[serde(default)]
    pub unlocked_stages: HashMap<String, bool>,
    #[serde(default)]
    pub key_accuracy: HashMap<String, f64>,
}

impl Progress {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Progress {
            path: path.into(),
            ..Progress::default()
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&self.path, data)
    }

    pub fn load(&mut self) -> std::io::Result<()> {
        let data = match std::fs::read_to_string(&self.path) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let loaded: Progress = serde_json::from_str(&data).map_err(std::io::Error::other)?;
        self.unlocked_stages = loaded.unlocked_stages;
        self.key_accuracy = loaded.key_accuracy;
        Ok(())
    }
}

/// `~/.config/totem-trainer` (falls back to `./.config/totem-trainer`).
pub fn config_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("totem-trainer")
}

pub fn history_path(dir: &Path) -> PathBuf {
    dir.join("history.jsonl")
}

pub fn packs_dir(dir: &Path) -> PathBuf {
    dir.join("packs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_stats_accuracy_and_latency() {
        let mut ks = KeyStats::default();
        ks.record_hit(Duration::from_millis(150));
        ks.record_hit(Duration::from_millis(200));
        ks.record_miss(Duration::from_millis(300));
        assert_eq!((ks.hits, ks.misses), (2, 1));
        assert!((ks.accuracy() - 2.0 / 3.0).abs() < 1e-9);
        assert!((ks.avg_latency() - 650.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn empty_key_stats_are_zero() {
        let ks = KeyStats::default();
        assert_eq!((ks.accuracy(), ks.avg_latency()), (0.0, 0.0));
    }

    #[test]
    fn session_wpm_uses_five_chars_per_word() {
        let s = Session {
            total_chars: 250,
            duration: Duration::from_secs(60),
            ..Session::default()
        };
        assert!((s.wpm() - 50.0).abs() < 1e-9);
        assert_eq!(Session::new().wpm(), 0.0);
        assert_eq!(Session::new().accuracy(), 0.0);
    }

    fn record(stage: &str) -> SessionRecord {
        SessionRecord {
            timestamp: Local::now(),
            stage: stage.into(),
            duration: 120.0,
            wpm: 34.5,
            accuracy: 0.92,
            total_keys: 248,
            per_key: HashMap::from([(
                "a".to_string(),
                KeyRecord {
                    hits: 30,
                    misses: 2,
                    avg_ms: 180.0,
                },
            )]),
        }
    }

    #[test]
    fn history_append_and_load() {
        let d = tempfile::tempdir().unwrap();
        let h = History::new(d.path().join("sub").join("history.jsonl"));
        h.append(&record("home_row")).unwrap();
        h.append(&record("top_row")).unwrap();
        let got = History::new(d.path().join("sub").join("history.jsonl"))
            .load()
            .unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].stage, "home_row");
        assert_eq!(got[0].per_key["a"].hits, 30);
        assert_eq!(got[1].stage, "top_row");
    }

    #[test]
    fn history_missing_file_is_empty() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            History::new(d.path().join("none.jsonl"))
                .load()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn history_skips_corrupt_lines() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("history.jsonl");
        let h = History::new(&path);
        h.append(&record("a")).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"not json\n\n").unwrap();
        h.append(&record("b")).unwrap();
        assert_eq!(h.load().unwrap().len(), 2);
    }

    #[test]
    fn reads_what_the_go_version_wrote() {
        let line = r#"{"timestamp":"2026-03-08T12:00:00.123456789+11:00","stage":"home_row","duration_secs":12.5,"wpm":30.2,"accuracy":0.95,"total_keys":40,"per_key":{"a":{"hits":3,"misses":1,"avg_ms":210.5}}}"#;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("history.jsonl");
        std::fs::write(
            &path,
            format!(
                "{line}\n{}\n",
                line.replace(
                    "\"per_key\":{\"a\":{\"hits\":3,\"misses\":1,\"avg_ms\":210.5}}",
                    "\"per_key\":null"
                )
            ),
        )
        .unwrap();
        let got = History::new(path).load().unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].duration, 12.5);
        assert_eq!(got[0].per_key["a"].misses, 1);
        assert!(got[1].per_key.is_empty());
    }

    #[test]
    fn written_json_uses_go_field_names() {
        let v = serde_json::to_value(record("s")).unwrap();
        for k in [
            "timestamp",
            "stage",
            "duration_secs",
            "wpm",
            "accuracy",
            "total_keys",
            "per_key",
        ] {
            assert!(v.get(k).is_some(), "missing {k}");
        }
        assert!(v["per_key"]["a"].get("avg_ms").is_some());
    }

    #[test]
    fn record_from_session_summarises() {
        let mut s = Session::new();
        s.total_chars = 10;
        s.correct = 9;
        s.duration = Duration::from_secs(6);
        let mut ks = KeyStats::default();
        ks.record_hit(Duration::from_millis(100));
        s.per_key.insert("x".into(), ks);
        let r = SessionRecord::from_session("st", &s, Local::now());
        assert_eq!(r.total_keys, 10);
        assert!((r.accuracy - 0.9).abs() < 1e-9);
        assert!((r.wpm - 20.0).abs() < 1e-9);
        assert_eq!(r.per_key["x"].hits, 1);
    }

    #[test]
    fn progress_save_and_load() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("progress.json");
        let mut p = Progress::new(&path);
        p.unlocked_stages = HashMap::from([("home_row".into(), true), ("top_row".into(), true)]);
        p.key_accuracy = HashMap::from([("a".into(), 0.97), ("r".into(), 0.88)]);
        p.save().unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(json.get("unlocked_stages").is_some() && json.get("key_accuracy").is_some());

        let mut p2 = Progress::new(&path);
        p2.load().unwrap();
        assert!(p2.unlocked_stages["top_row"]);
        assert_eq!(p2.key_accuracy["r"], 0.88);
    }

    #[test]
    fn progress_load_missing_is_ok() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Progress::new(d.path().join("none.json"));
        p.load().unwrap();
        assert!(p.unlocked_stages.is_empty());
    }

    #[test]
    fn config_dir_is_under_home_config() {
        let d = config_dir();
        assert!(d.is_absolute());
        assert!(d.ends_with(".config/totem-trainer"));
        assert_eq!(history_path(&d).file_name().unwrap(), "history.jsonl");
        assert_eq!(packs_dir(&d).file_name().unwrap(), "packs");
    }
}
