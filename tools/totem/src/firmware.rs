//! Local firmware builds and `totem firmware fetch`.

use crate::halves::Side;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

/// Local build directories `firmware/*/`, newest first.
pub fn local_builds(repo: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(repo.join("firmware")) else {
        return Vec::new();
    };
    let mut v: Vec<(SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let m = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (m, e.path())
        })
        .collect();
    v.sort_by(|a, b| b.cmp(a));
    v.into_iter().map(|(_, p)| p).collect()
}

/// `totem_<side>-*.uf2` directly inside `dir`.
pub fn uf2_in(dir: &Path, side: Side) -> Option<PathBuf> {
    let prefix = format!("totem_{}-", side.name());
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".uf2"))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Newest `firmware/*/totem_<side>-*.uf2` by directory mtime.
pub fn newest_uf2(repo: &Path, side: Side) -> Option<PathBuf> {
    local_builds(repo)
        .into_iter()
        .find_map(|d| uf2_in(&d, side))
}

/// Recursively find `.uf2` files under `dir`.
fn find_uf2s(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            find_uf2s(&p, out);
        } else if p.extension().is_some_and(|x| x == "uf2") {
            out.push(p);
        }
    }
}

// ---------- gh ----------

/// Run `gh` with a timeout; returns stdout.
pub fn gh(args: &[&str], cwd: &Path, timeout: Duration) -> Result<String> {
    let mut child = Command::new("gh")
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run `gh` (is the GitHub CLI installed?)")?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut stdout, &mut s).ok();
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut stderr, &mut s).ok();
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "`gh {}` timed out after {}s",
                args.join(" "),
                timeout.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let out = out_t.join().unwrap_or_default();
    let err = err_t.join().unwrap_or_default();
    if !status.success() {
        bail!("`gh {}` failed: {}", args.join(" "), err.trim());
    }
    Ok(out)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub database_id: u64,
    pub head_sha: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub conclusion: String,
    #[serde(default)]
    pub created_at: String,
}

pub fn parse_runs(json: &str) -> Result<Vec<Run>> {
    Ok(serde_json::from_str(json)?)
}

/// Latest run (of any outcome) for a workflow on a branch.
pub fn latest_run(repo: &Path, branch: &str) -> Result<Option<Run>> {
    let out = gh(
        &[
            "run",
            "list",
            "--workflow",
            "build.yml",
            "--branch",
            branch,
            "--limit",
            "1",
            "--json",
            "status,conclusion,createdAt,headSha,databaseId",
        ],
        repo,
        Duration::from_secs(20),
    )?;
    Ok(parse_runs(&out)?.into_iter().next())
}

pub fn short_sha(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

/// Directory name for a build: `<branch>-<short sha>`.
pub fn build_dir_name(branch: &str, sha: &str) -> String {
    format!("{}-{}", branch.replace('/', "-"), short_sha(sha))
}

pub fn has_both(dir: &Path) -> bool {
    uf2_in(dir, Side::Left).is_some() && uf2_in(dir, Side::Right).is_some()
}

pub fn fetch(repo: &Path, run: Option<u64>, branch: &str) -> Result<()> {
    let (id, sha, branch) = match run {
        Some(id) => {
            let out = gh(
                &[
                    "run",
                    "view",
                    &id.to_string(),
                    "--json",
                    "headSha,headBranch",
                ],
                repo,
                Duration::from_secs(20),
            )?;
            let v: serde_json::Value = serde_json::from_str(&out)?;
            let sha = v["headSha"]
                .as_str()
                .context("run has no headSha")?
                .to_string();
            let b = v["headBranch"].as_str().unwrap_or(branch).to_string();
            (id, sha, b)
        }
        None => {
            let out = gh(
                &[
                    "run",
                    "list",
                    "--workflow",
                    "build.yml",
                    "--branch",
                    branch,
                    "--status",
                    "success",
                    "--limit",
                    "1",
                    "--json",
                    "status,conclusion,createdAt,headSha,databaseId",
                ],
                repo,
                Duration::from_secs(20),
            )?;
            let Some(r) = parse_runs(&out)?.into_iter().next() else {
                bail!("no successful build.yml run found on branch {branch}");
            };
            (r.database_id, r.head_sha, branch.to_string())
        }
    };
    let dir = repo.join("firmware").join(build_dir_name(&branch, &sha));
    if has_both(&dir) {
        println!("already downloaded: {}", dir.display());
    } else {
        std::fs::create_dir_all(&dir)?;
        println!("downloading run {id} ({}) ...", short_sha(&sha));
        gh(
            &[
                "run",
                "download",
                &id.to_string(),
                "-n",
                "firmware",
                "-D",
                &dir.to_string_lossy(),
            ],
            repo,
            Duration::from_secs(180),
        )?;
    }
    let mut files = Vec::new();
    find_uf2s(&dir, &mut files);
    files.sort();
    if files.is_empty() {
        bail!(
            "download finished but no .uf2 files found in {}",
            dir.display()
        );
    }
    for f in files {
        println!("{}", f.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn picks_newest_directory_with_file() {
        let d = tempfile::tempdir().unwrap();
        let fw = d.path().join("firmware");
        touch(&fw.join("old-aaaaaaa/totem_left-seeeduino_xiao_ble-zmk.uf2"));
        touch(&fw.join("old-aaaaaaa/totem_right-seeeduino_xiao_ble-zmk.uf2"));
        std::thread::sleep(Duration::from_millis(30));
        touch(&fw.join("new-bbbbbbb/totem_left-seeeduino_xiao_ble-zmk.uf2"));
        // loose top-level files are ignored
        touch(&fw.join("totem_right-seeeduino_xiao_ble-zmk.uf2"));
        let builds = local_builds(d.path());
        assert!(builds[0].ends_with("new-bbbbbbb"));
        let l = newest_uf2(d.path(), Side::Left).unwrap();
        assert!(l.to_string_lossy().contains("new-bbbbbbb"));
        // the newest dir has no right half, so fall back to the older dir
        let r = newest_uf2(d.path(), Side::Right).unwrap();
        assert!(r.to_string_lossy().contains("old-aaaaaaa"));
        assert!(has_both(&fw.join("old-aaaaaaa")));
        assert!(!has_both(&fw.join("new-bbbbbbb")));
    }

    #[test]
    fn empty_when_no_firmware_dir() {
        let d = tempfile::tempdir().unwrap();
        assert!(local_builds(d.path()).is_empty());
        assert!(newest_uf2(d.path(), Side::Left).is_none());
    }

    #[test]
    fn names_and_runs() {
        assert_eq!(build_dir_name("main", "2e65410abcdef"), "main-2e65410");
        assert_eq!(build_dir_name("feat/x", "abc"), "feat-x-abc");
        let runs = parse_runs(
            r#"[{"conclusion":"success","createdAt":"2026-12-01T10:00:00Z","databaseId":42,"headSha":"abcdef0123","status":"completed"}]"#,
        )
        .unwrap();
        assert_eq!(runs[0].database_id, 42);
        assert_eq!(runs[0].conclusion, "success");
        assert!(parse_runs("[]").unwrap().is_empty());
    }

    #[test]
    fn finds_nested_uf2() {
        let d = tempfile::tempdir().unwrap();
        touch(&d.path().join("a/b/totem_left-x.uf2"));
        touch(&d.path().join("a/readme.txt"));
        let mut v = vec![];
        find_uf2s(d.path(), &mut v);
        assert_eq!(v.len(), 1);
    }
}
