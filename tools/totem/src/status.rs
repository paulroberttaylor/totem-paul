//! `totem status`: one screen summarising the keyboard and its firmware.

use crate::firmware::{latest_run, local_builds, short_sha};
use crate::halves::{halves_path, load, zmk_devices};
use anyhow::Result;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

pub struct Args {
    pub json: bool,
    pub no_ble: bool,
    pub no_network: bool,
}

/// Does a local build directory name (`main-2e65410`) correspond to this commit?
pub fn dir_matches_sha(dir_name: &str, sha: &str) -> bool {
    let short = short_sha(sha);
    !short.is_empty() && dir_name.ends_with(short)
}

fn age_note(local: Option<&str>, run_sha: &str) -> &'static str {
    match local {
        Some(d) if dir_matches_sha(d, run_sha) => "local copy is the latest build",
        Some(_) => "a newer build is available: totem firmware fetch",
        None => "nothing downloaded yet: totem firmware fetch",
    }
}

pub fn run(repo: &Path, a: &Args) -> Result<i32> {
    // USB
    let halves = halves_path().and_then(|p| load(&p)).unwrap_or_default();
    let usb: Vec<Value> = match zmk_devices() {
        Ok(devs) => devs
            .iter()
            .map(|d| {
                let side = d
                    .serial
                    .as_deref()
                    .and_then(|s| halves.side_of(s))
                    .map(|s| s.name());
                json!({ "name": d.name, "half": side })
            })
            .collect(),
        Err(e) => {
            eprintln!("warning: could not list USB devices: {e}");
            vec![]
        }
    };
    // Bootloader
    let boot: Vec<Value> = uf2_flash::find_bootloader_volumes(Path::new("/Volumes"))
        .into_iter()
        .map(|v| {
            json!({
                "volume": v.path.file_name().map(|n| n.to_string_lossy().into_owned()),
                "model": v.info.model,
            })
        })
        .collect();
    // Studio port
    let ports = zmk_studio::find_ports().map(|p| p.len()).unwrap_or(0);
    // Bluetooth
    let ble: Value = if a.no_ble {
        json!({ "skipped": true })
    } else {
        match zmk_ble::read_batteries_blocking("totem", Duration::from_secs(10)) {
            Ok(b) => json!({
                "name": b.name,
                "batteries": b.readings.iter().map(|r| json!({"label": r.display_label(), "percent": r.percent})).collect::<Vec<_>>(),
            }),
            Err(zmk_ble::Error::BluetoothBlocked) => {
                json!({ "warning": zmk_ble::Error::BluetoothBlocked.to_string() })
            }
            Err(e) => json!({ "error": e.to_string() }),
        }
    };
    // Firmware
    let local = local_builds(repo)
        .into_iter()
        .next()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    let remote: Value = if a.no_network {
        json!({ "skipped": true })
    } else {
        match latest_run(repo, "main") {
            Ok(Some(r)) => json!({
                "status": r.status, "conclusion": r.conclusion, "created_at": r.created_at,
                "sha": short_sha(&r.head_sha), "run_id": r.database_id,
                "note": age_note(local.as_deref(), &r.head_sha),
            }),
            Ok(None) => json!({ "error": "no build runs found on main" }),
            Err(e) => json!({ "error": e.to_string() }),
        }
    };
    if a.json {
        let v = json!({
            "usb": usb, "bootloader": boot, "studio_ports": ports,
            "bluetooth": ble, "github_build": remote, "local_firmware": local,
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(0);
    }
    println!("Totem status\n");
    if usb.is_empty() {
        println!("USB:         no ZMK keyboard connected");
    }
    for d in &usb {
        let half = d["half"]
            .as_str()
            .map(|h| format!(" ({h} half)"))
            .unwrap_or_default();
        println!(
            "USB:         {}{half}",
            d["name"].as_str().unwrap_or("ZMK keyboard")
        );
    }
    if boot.is_empty() {
        println!("Bootloader:  no UF2 drive mounted");
    }
    for b in &boot {
        println!(
            "Bootloader:  drive {} ({})",
            b["volume"].as_str().unwrap_or("?"),
            b["model"].as_str().unwrap_or("unknown model")
        );
    }
    if ports == 0 {
        println!("Studio:      no Studio serial port");
    } else {
        println!("Studio:      serial port present ({ports})");
    }
    if ble["skipped"].is_boolean() {
        println!("Bluetooth:   skipped (--no-ble)");
    } else if let Some(w) = ble["warning"].as_str() {
        println!("Bluetooth:   warning: {w}");
    } else if let Some(e) = ble["error"].as_str() {
        println!("Bluetooth:   {e}");
    } else {
        let bats: Vec<String> = ble["batteries"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| format!("{} {}%", b["label"].as_str().unwrap_or("?"), b["percent"]))
            .collect();
        println!(
            "Bluetooth:   {}: {}",
            ble["name"].as_str().unwrap_or("keyboard"),
            bats.join(", ")
        );
    }
    if remote["skipped"].is_boolean() {
        println!("Latest build: skipped (--no-network)");
    } else if let Some(e) = remote["error"].as_str() {
        println!("Latest build: {e}");
    } else {
        let outcome = match remote["conclusion"].as_str() {
            Some(c) if !c.is_empty() => c.to_string(),
            _ => remote["status"].as_str().unwrap_or("?").to_string(),
        };
        println!(
            "Latest build: {} on main @ {} ({})",
            outcome,
            remote["sha"].as_str().unwrap_or("?"),
            remote["created_at"].as_str().unwrap_or("?")
        );
        println!("              {}", remote["note"].as_str().unwrap_or(""));
    }
    match &local {
        Some(d) => println!("Local build: firmware/{d}"),
        None => println!("Local build: none in firmware/"),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha_matching() {
        assert!(dir_matches_sha("studio-2e65410", "2e65410abcdef0123"));
        assert!(!dir_matches_sha("studio-2e65410", "ffffffffff"));
        assert!(!dir_matches_sha("studio-2e65410", ""));
    }

    #[test]
    fn notes() {
        assert!(age_note(Some("main-abc1234"), "abc1234ff").contains("latest"));
        assert!(age_note(Some("main-abc1234"), "9999999ff").contains("newer"));
        assert!(age_note(None, "abc").contains("nothing"));
    }
}
