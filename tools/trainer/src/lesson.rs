//! Stages and exercise generation.

use rand::Rng;
use rand::seq::IndexedRandom;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::pack::{self, Pack};

const COMMON_WORDS_RAW: &str = include_str!("../data/common.txt");

/// A set of keys to practise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stage {
    pub name: String,
    /// Typeable characters in this stage.
    pub keys: Vec<String>,
    /// Empty for built-in stages.
    pub pack: String,
    /// Empty = use [`common_words`].
    pub words: Vec<String>,
    /// Empty = generate from words.
    pub snippets: Vec<String>,
}

fn keys(chars: &str) -> Vec<String> {
    chars.chars().map(|c| c.to_string()).collect()
}

fn stage(name: &str, ks: Vec<String>) -> Stage {
    Stage {
        name: name.to_string(),
        keys: ks,
        ..Stage::default()
    }
}

pub fn home_row() -> Stage {
    stage("home_row", keys("arstgmneio"))
}

pub fn top_row() -> Stage {
    stage("top_row", keys("qwfpbjluy;"))
}

pub fn bottom_row() -> Stage {
    stage("bottom_row", keys("zxcdvkh,./"))
}

pub fn full_alpha() -> Stage {
    let mut k = home_row().keys;
    k.extend(top_row().keys);
    k.extend(bottom_row().keys);
    stage("full_alpha", k)
}

pub fn numbers() -> Stage {
    stage("numbers", keys("0123456789"))
}

pub fn symbols() -> Stage {
    stage("symbols", keys("!@#$%^&*~`_|'\"{}[]()+-="))
}

pub fn mixed() -> Stage {
    let mut k = full_alpha().keys;
    k.extend(numbers().keys);
    k.extend(symbols().keys);
    k.push(" ".into());
    stage("mixed", k)
}

/// All built-in stages in progression order.
pub fn all_stages() -> Vec<Stage> {
    vec![
        home_row(),
        top_row(),
        bottom_row(),
        full_alpha(),
        numbers(),
        symbols(),
        mixed(),
    ]
}

/// Built-in stages, embedded packs, then user packs from `dir`.
pub fn all_stages_with_packs(dir: &Path) -> (Vec<Stage>, Vec<pack::PackError>) {
    let mut stages = all_stages();
    for p in pack::embedded_packs() {
        stages.extend(p.stages());
    }
    let (packs, errs) = pack::load_packs(dir);
    for p in packs {
        stages.extend(p.stages());
    }
    (stages, errs)
}

/// Stages of a single pack (convenience for tests).
pub fn pack_stages(p: &Pack) -> Vec<Stage> {
    p.stages()
}

/// Words whose every character is in `allowed`.
pub fn filter_words(words: &[String], allowed: &HashSet<char>) -> Vec<String> {
    words
        .iter()
        .filter(|w| !w.is_empty() && w.chars().all(|c| allowed.contains(&c)))
        .cloned()
        .collect()
}

/// Set of characters appearing in the given keys.
pub fn allowed_set(keys: &[String]) -> HashSet<char> {
    keys.iter().flat_map(|k| k.chars()).collect()
}

/// Pick `word_count` random words, joined with spaces.
pub fn generate_exercise<R: Rng + ?Sized>(
    rng: &mut R,
    words: &[String],
    word_count: usize,
) -> String {
    if words.is_empty() {
        return String::new();
    }
    (0..word_count)
        .map(|_| words.choose(rng).map(String::as_str).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bias word selection toward words containing weak keys.
pub fn generate_weighted_exercise<R: Rng + ?Sized>(
    rng: &mut R,
    words: &[String],
    word_count: usize,
    weak_keys: &HashMap<String, f64>,
) -> String {
    if words.is_empty() {
        return String::new();
    }
    let pool: Vec<(&String, f64)> = words
        .iter()
        .map(|w| {
            let weight = 1.0
                + w.chars()
                    .filter_map(|c| weak_keys.get(&c.to_string()))
                    .sum::<f64>();
            (w, weight)
        })
        .collect();
    let total: f64 = pool.iter().map(|p| p.1).sum();
    (0..word_count)
        .map(|_| {
            let r = rng.random::<f64>() * total;
            let mut cum = 0.0;
            for (w, weight) in &pool {
                cum += weight;
                if r <= cum {
                    return w.as_str();
                }
            }
            pool.last().map(|p| p.0.as_str()).unwrap_or("")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Repeat a bigram `count` times, space separated.
pub fn bigram_drill(bigram: &str, count: usize) -> String {
    vec![bigram; count].join(" ")
}

pub fn terminal_snippets() -> Vec<String> {
    [
        "ls -la",
        "cd ~/projects",
        "git status",
        "git push origin main",
        "grep -r 'TODO' .",
        "cat ~/.bashrc",
        "echo $HOME",
        "mkdir -p src/lib",
        "rm -rf build/",
        "curl -s https://api",
        "docker ps -a",
        "ssh user@host",
        "tar -xzf archive.tar.gz",
        "find . -name '*.go'",
        "export PATH=$PATH:/usr/local/bin",
        "tmux new -s dev",
        "ctrl+c",
        "pip install -r requirements.txt",
        "npm run build && npm test",
        "chmod 755 script.sh",
    ]
    .map(String::from)
    .to_vec()
}

/// Exercises made only of SYM-layer characters.
pub fn symbol_snippets() -> Vec<String> {
    [
        // Quoting pairs
        "''",
        "\"\"",
        "' '",
        "\" \"",
        // Bracket pairs
        "{}",
        "[]",
        "()",
        "(())",
        "[[]]",
        "{{}}",
        "[()]",
        "{[]}",
        "({[]})",
        // Operators
        "+ -",
        "= +",
        "- =",
        "+ = -",
        "< >",
        "<= >=",
        "< = >",
        "+ - = < >",
        // Tilde and backtick
        "~ ~",
        "` `",
        "~ ` ~",
        "`` ~ ``",
        // Underscore and pipe
        "_ _",
        "| |",
        "_ | _",
        "| _ |",
        // Mixed drills
        "! @ # $ %",
        "^ & * ' \"",
        "~ ` _ | {",
        "} + - = <",
        "! ' \" ( )",
        "[ ] { } \\",
        // Realistic patterns (SYM chars only)
        "!= ==",
        "|| &&",
        "<< >>",
        "#{}",
        "${}",
        "!()",
        "@[]",
        "'_'",
        "\"_\"",
        "|>",
        "<|",
        "(*)",
        "[*]",
        "{*}",
        "+ = - < > ! @ # $ %",
        "^ & * ~ ` _ | \\ ' \"",
        "( ) [ ] { } + - = <",
    ]
    .map(String::from)
    .to_vec()
}

/// Pick a random snippet.
pub fn generate_snippet_exercise<R: Rng + ?Sized>(rng: &mut R, snippets: &[String]) -> String {
    snippets.choose(rng).cloned().unwrap_or_default()
}

/// The embedded list of common English words.
pub fn common_words() -> Vec<String> {
    COMMON_WORDS_RAW
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// Build the text to type for a stage (same rules as the Go app).
pub fn exercise_for_stage<R: Rng + ?Sized>(rng: &mut R, stage: &Stage) -> String {
    if !stage.snippets.is_empty() {
        return generate_snippet_exercise(rng, &stage.snippets);
    }
    match stage.name.as_str() {
        "symbols" => generate_exercise(rng, &symbol_snippets(), 10),
        "numbers" => generate_exercise(rng, &stage.keys, 20),
        _ => {
            let mut allowed = allowed_set(&stage.keys);
            allowed.insert(' ');
            let pool = if stage.words.is_empty() {
                common_words()
            } else {
                stage.words.clone()
            };
            let words = filter_words(&pool, &allowed);
            let ex = generate_exercise(rng, &words, 15);
            if ex.is_empty() {
                generate_exercise(rng, &stage.keys, 20)
            } else {
                ex
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn set(chars: &str) -> HashSet<char> {
        chars.chars().collect()
    }

    #[test]
    fn stage_keys_home_row_is_colemak_dhm() {
        assert_eq!(
            home_row().keys,
            strings(&["a", "r", "s", "t", "g", "m", "n", "e", "i", "o"])
        );
    }

    #[test]
    fn all_stages_in_progression_order() {
        let names: Vec<String> = all_stages().into_iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "home_row",
                "top_row",
                "bottom_row",
                "full_alpha",
                "numbers",
                "symbols",
                "mixed"
            ]
        );
    }

    #[test]
    fn composite_stages_are_unions() {
        assert_eq!(full_alpha().keys.len(), 30);
        assert_eq!(symbols().keys.len(), 23);
        let m = mixed();
        assert_eq!(m.keys.len(), 30 + 10 + 23 + 1);
        assert_eq!(m.keys.last().map(String::as_str), Some(" "));
    }

    #[test]
    fn filter_words_keeps_only_allowed() {
        let words = strings(&["the", "and", "hello", "test", "art", "rate"]);
        let got = filter_words(&words, &set("thear"));
        assert_eq!(got, strings(&["the", "art", "rate"]));
    }

    #[test]
    fn filter_words_empty_input() {
        assert!(filter_words(&[], &set("a")).is_empty());
    }

    #[test]
    fn exercise_uses_only_allowed_keys() {
        let words = strings(&["the", "and", "art", "rate", "ear", "tear", "heat"]);
        let allowed = set("thear");
        let ex = generate_exercise(&mut rng(), &filter_words(&words, &allowed), 5);
        assert!(ex.chars().all(|c| c == ' ' || allowed.contains(&c)), "{ex}");
        assert_eq!(ex.split(' ').count(), 5);
    }

    #[test]
    fn exercise_empty_words() {
        assert_eq!(generate_exercise(&mut rng(), &[], 5), "");
    }

    #[test]
    fn weighted_exercise_has_requested_word_count() {
        let words = strings(&["art", "the", "rate"]);
        let weak = HashMap::from([("r".to_string(), 5.0)]);
        let ex = generate_weighted_exercise(&mut rng(), &words, 10, &weak);
        assert_eq!(ex.split_whitespace().count(), 10);
    }

    #[test]
    fn weighted_exercise_prefers_weak_key_words() {
        let words = strings(&["aaa", "rrr"]);
        let weak = HashMap::from([("r".to_string(), 50.0)]);
        let ex = generate_weighted_exercise(&mut rng(), &words, 200, &weak);
        let r = ex.split(' ').filter(|w| *w == "rrr").count();
        assert!(r > 150, "rrr picked only {r} of 200");
    }

    #[test]
    fn weighted_exercise_empty_words() {
        assert_eq!(
            generate_weighted_exercise(&mut rng(), &[], 5, &HashMap::new()),
            ""
        );
    }

    #[test]
    fn bigram_drill_repeats() {
        let d = bigram_drill("st", 10);
        assert_eq!(d.split(' ').count(), 10);
        assert!(d.contains("st"));
    }

    #[test]
    fn snippet_lists_not_empty() {
        assert!(!terminal_snippets().is_empty());
        assert!(!symbol_snippets().is_empty());
    }

    #[test]
    fn symbol_snippets_use_only_symbol_layer_chars() {
        // Every character must be typeable on SYM (or be a space between keys).
        let sym = "@#$%^&*+<>~|`'\"!{}-=\\()[]_;:?";
        for s in symbol_snippets() {
            for c in s.chars() {
                assert!(
                    c == ' ' || sym.contains(c),
                    "{c:?} in {s:?} is not a SYM char"
                );
            }
        }
    }

    #[test]
    fn snippet_stage_uses_snippets() {
        let st = Stage {
            name: "test_snippets".into(),
            keys: strings(&["a", "b"]),
            snippets: strings(&["abc def", "ghi jkl"]),
            ..Stage::default()
        };
        let mut r = rng();
        for _ in 0..20 {
            let ex = exercise_for_stage(&mut r, &st);
            assert!(ex == "abc def" || ex == "ghi jkl", "{ex}");
        }
    }

    #[test]
    fn common_words_are_lowercase_and_plentiful() {
        let w = common_words();
        assert!(w.len() >= 100, "{}", w.len());
        assert!(
            w.iter()
                .all(|w| !w.is_empty() && !w.chars().any(|c| c.is_ascii_uppercase()))
        );
    }

    #[test]
    fn home_row_words_exist() {
        let f = filter_words(&common_words(), &allowed_set(&home_row().keys));
        assert!(f.len() >= 5, "{f:?}");
    }

    #[test]
    fn home_row_stage_exercise() {
        let ex = exercise_for_stage(&mut rng(), &home_row());
        assert!(!ex.is_empty());
        let allowed = allowed_set(&home_row().keys);
        assert!(ex.chars().all(|c| c == ' ' || allowed.contains(&c)), "{ex}");
    }

    #[test]
    fn numbers_stage_exercise_is_twenty_digits() {
        let ex = exercise_for_stage(&mut rng(), &numbers());
        let parts: Vec<&str> = ex.split(' ').collect();
        assert_eq!(parts.len(), 20);
        assert!(
            parts
                .iter()
                .all(|p| p.len() == 1 && p.chars().all(|c| c.is_ascii_digit()))
        );
    }

    #[test]
    fn symbols_stage_exercise_comes_from_symbol_snippets() {
        let ex = exercise_for_stage(&mut rng(), &symbols());
        assert!(!ex.is_empty());
        assert!(!ex.chars().any(|c| c.is_ascii_alphanumeric()), "{ex}");
    }

    #[test]
    fn stage_without_matching_words_falls_back_to_keys() {
        let st = Stage {
            name: "odd".into(),
            keys: strings(&["#", "$"]),
            ..Stage::default()
        };
        let ex = exercise_for_stage(&mut rng(), &st);
        assert_eq!(ex.split(' ').count(), 20);
        assert!(ex.chars().all(|c| matches!(c, '#' | '$' | ' ')));
    }

    #[test]
    fn apex_embedded_stages_follow_builtin_ones() {
        let dir = tempfile::tempdir().unwrap();
        let (stages, errs) = all_stages_with_packs(dir.path());
        assert!(errs.is_empty());
        assert_eq!(stages.len(), 7 + 2);
        assert_eq!(stages[7].pack, "Apex");
        assert_eq!(stages[7].name, "keywords");
        assert_eq!(stages[8].name, "snippets");
    }

    #[test]
    fn apex_keyword_stage_inherits_pack_words() {
        let dir = tempfile::tempdir().unwrap();
        let (stages, _) = all_stages_with_packs(dir.path());
        let kw = &stages[7];
        assert!(kw.words.iter().any(|w| w == "public"));
        let ex = exercise_for_stage(&mut rng(), kw);
        assert!(
            ex.split(' ').all(|w| kw.words.contains(&w.to_string())),
            "{ex}"
        );
    }

    #[test]
    fn apex_snippet_stage_types_a_snippet_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let (stages, _) = all_stages_with_packs(dir.path());
        let st = &stages[8];
        let ex = exercise_for_stage(&mut rng(), st);
        assert!(st.snippets.contains(&ex));
    }
}
