//! JSON stage packs (embedded and from `~/.config/totem-trainer/packs`).

use serde::Deserialize;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::lesson::Stage;

/// Packs shipped inside the binary: (file name, JSON).
const EMBEDDED: &[(&str, &str)] = &[("apex.json", include_str!("../packs/apex.json"))];

/// A problem loading one pack file.
#[derive(Debug)]
pub struct PackError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pack {}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for PackError {}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Pack {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default, rename = "stages")]
    pub raw_stages: Vec<PackStage>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PackStage {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default)]
    pub snippets: Vec<String>,
}

impl Pack {
    /// Convert to stages; stage words inherit from the pack when unset.
    pub fn stages(&self) -> Vec<Stage> {
        self.raw_stages
            .iter()
            .map(|ps| Stage {
                name: ps.name.clone(),
                keys: ps.keys.clone(),
                pack: self.name.clone(),
                words: if ps.words.is_empty() {
                    self.words.clone()
                } else {
                    ps.words.clone()
                },
                snippets: ps.snippets.clone(),
            })
            .collect()
    }
}

fn err(path: &Path, message: impl Into<String>) -> PackError {
    PackError {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

/// Parse and validate pack JSON; `origin` is only used in error messages.
pub fn parse_pack(json: &str, origin: &Path) -> Result<Pack, PackError> {
    let p: Pack = serde_json::from_str(json).map_err(|e| err(origin, format!("parsing: {e}")))?;
    if p.name.is_empty() {
        return Err(err(origin, "name is required"));
    }
    for (i, s) in p.raw_stages.iter().enumerate() {
        if s.keys.is_empty() {
            return Err(err(origin, format!("stage {i} ({:?}) has no keys", s.name)));
        }
    }
    Ok(p)
}

/// Read and validate a single pack file.
pub fn load_pack(path: &Path) -> Result<Pack, PackError> {
    let data = std::fs::read_to_string(path).map_err(|e| err(path, format!("reading: {e}")))?;
    parse_pack(&data, path)
}

/// Load every `*.json` in `dir`, sorted by file name. A missing dir yields nothing;
/// per-file errors are collected and do not stop loading.
pub fn load_packs(dir: &Path) -> (Vec<Pack>, Vec<PackError>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (vec![], vec![]),
        Err(e) => {
            return (
                vec![],
                vec![err(dir, format!("reading pack directory: {e}"))],
            );
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let (mut packs, mut errs) = (vec![], vec![]);
    for f in files {
        match load_pack(&f) {
            Ok(p) => packs.push(p),
            Err(e) => errs.push(e),
        }
    }
    (packs, errs)
}

/// Packs compiled into the binary (invalid ones are skipped).
pub fn embedded_packs() -> Vec<Pack> {
    EMBEDDED
        .iter()
        .filter_map(|(name, json)| parse_pack(json, Path::new(name)).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(dir: &Path, name: &str, data: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn load_valid_pack() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "test.json",
            r#"{
                "name": "TestPack", "description": "A test pack", "words": ["hello", "world"],
                "stages": [
                    {"name": "basics", "keys": ["a", "b", "c"], "words": ["abc", "cab"]},
                    {"name": "snippets", "keys": ["a", "b"], "snippets": ["a = b;"]}
                ]
            }"#,
        );
        let pack = load_pack(&p).unwrap();
        assert_eq!(pack.name, "TestPack");
        assert_eq!(pack.raw_stages.len(), 2);
        assert_eq!(pack.raw_stages[0].name, "basics");
        assert_eq!(pack.raw_stages[1].snippets.len(), 1);
    }

    #[test]
    fn invalid_json_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let p = write(d.path(), "bad.json", "{not json");
        assert!(load_pack(&p).is_err());
    }

    #[test]
    fn missing_name_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "noname.json",
            r#"{"stages":[{"name":"s1","keys":["a"]}]}"#,
        );
        let e = load_pack(&p).unwrap_err();
        assert!(e.message.contains("name"), "{e}");
    }

    #[test]
    fn stage_without_keys_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "nokeys.json",
            r#"{"name":"Test","stages":[{"name":"empty"}]}"#,
        );
        let e = load_pack(&p).unwrap_err();
        assert!(e.message.contains("no keys"), "{e}");
    }

    #[test]
    fn stages_inherit_pack_words() {
        let d = tempfile::tempdir().unwrap();
        let p = write(
            d.path(),
            "inherit.json",
            r#"{"name":"Inherit","words":["pack","level"],"stages":[
                {"name":"s1","keys":["a"]},
                {"name":"s2","keys":["b"],"words":["stage","level"]}]}"#,
        );
        let stages = load_pack(&p).unwrap().stages();
        assert_eq!(stages[0].words, ["pack", "level"]);
        assert_eq!(stages[1].words, ["stage", "level"]);
        assert_eq!(stages[0].pack, "Inherit");
        assert_eq!(stages[1].pack, "Inherit");
    }

    #[test]
    fn empty_dir_has_no_packs() {
        let d = tempfile::tempdir().unwrap();
        let (packs, errs) = load_packs(d.path());
        assert!(packs.is_empty() && errs.is_empty());
    }

    #[test]
    fn nonexistent_dir_is_not_an_error() {
        let (packs, errs) = load_packs(Path::new("/nonexistent/path/that/does/not/exist"));
        assert!(packs.is_empty() && errs.is_empty());
    }

    #[test]
    fn dir_loading_is_sorted_and_collects_errors() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "b.json",
            r#"{"name":"B","stages":[{"name":"x","keys":["a"]}]}"#,
        );
        write(
            d.path(),
            "a.json",
            r#"{"name":"A","stages":[{"name":"x","keys":["a"]}]}"#,
        );
        write(d.path(), "broken.json", "nope");
        write(d.path(), "notes.txt", "ignored");
        let (packs, errs) = load_packs(d.path());
        assert_eq!(
            packs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["A", "B"]
        );
        assert_eq!(errs.len(), 1);
    }

    #[test]
    fn embedded_apex_pack_loads() {
        let packs = embedded_packs();
        let apex = packs.iter().find(|p| p.name == "Apex").expect("Apex pack");
        assert!(apex.raw_stages.len() >= 2);
    }
}
