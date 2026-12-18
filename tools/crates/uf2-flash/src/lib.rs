//! Find UF2 bootloader volumes, validate UF2 images and flash them safely.

use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid UF2: {0}")]
    InvalidUf2(String),
    #[error("copy failed and volume did not disappear: {0}")]
    CopyFailed(String),
    #[error("system_profiler failed: {0}")]
    Profiler(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Uf2Info {
    pub raw: String,
    pub bootloader: Option<String>,
    pub model: Option<String>,
    pub board_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BootVolume {
    pub path: PathBuf,
    pub info: Uf2Info,
}

/// Parse the text of `INFO_UF2.TXT`.
pub fn parse_info(text: &str) -> Uf2Info {
    let mut info = Uf2Info {
        raw: text.to_string(),
        bootloader: None,
        model: None,
        board_id: None,
    };
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if i == 0 && !line.is_empty() {
            info.bootloader = Some(line.to_string());
        } else if let Some(v) = line.strip_prefix("Model:") {
            info.model = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("Board-ID:") {
            info.board_id = Some(v.trim().to_string());
        }
    }
    info
}

/// Volumes under `root` containing `INFO_UF2.TXT`, sorted by path.
pub fn find_bootloader_volumes(root: &Path) -> Vec<BootVolume> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<BootVolume> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let text = std::fs::read_to_string(path.join("INFO_UF2.TXT")).ok()?;
            Some(BootVolume {
                path,
                info: parse_info(&text),
            })
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

pub fn wait_for_volume(root: &Path, timeout: Duration, poll: Duration) -> Option<BootVolume> {
    let start = Instant::now();
    loop {
        if let Some(v) = find_bootloader_volumes(root).into_iter().next() {
            return Some(v);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(poll);
    }
}

pub const NRF52840_FAMILY: u32 = 0xADA5_2840;

const MAGIC0: u32 = 0x0A32_4655;
const MAGIC1: u32 = 0x9E5D_5157;
const MAGIC_END: u32 = 0x0AB1_6F30;
const FLAG_FAMILY: u32 = 0x0000_2000;
const BLOCK: usize = 512;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Uf2Summary {
    pub blocks: usize,
    pub family_ids: BTreeSet<u32>,
    pub payload_bytes: usize,
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn inspect_uf2(bytes: &[u8]) -> Result<Uf2Summary, Error> {
    if bytes.is_empty() {
        return Err(Error::InvalidUf2("empty file".into()));
    }
    if !bytes.len().is_multiple_of(BLOCK) {
        return Err(Error::InvalidUf2(format!(
            "length {} is not a multiple of 512",
            bytes.len()
        )));
    }
    let mut s = Uf2Summary {
        blocks: 0,
        family_ids: BTreeSet::new(),
        payload_bytes: 0,
    };
    for (i, b) in bytes.chunks_exact(BLOCK).enumerate() {
        if u32_at(b, 0) != MAGIC0 || u32_at(b, 4) != MAGIC1 || u32_at(b, 508) != MAGIC_END {
            return Err(Error::InvalidUf2(format!("block {i} has bad magic")));
        }
        let flags = u32_at(b, 8);
        let size = u32_at(b, 16) as usize;
        if size > 476 {
            return Err(Error::InvalidUf2(format!(
                "block {i} payload size {size} too large"
            )));
        }
        if flags & FLAG_FAMILY != 0 {
            s.family_ids.insert(u32_at(b, 28));
        }
        s.payload_bytes += size;
        s.blocks += 1;
    }
    Ok(s)
}

/// Like [`inspect_uf2`], but every block must carry exactly `family`.
pub fn validate_uf2(bytes: &[u8], family: u32) -> Result<Uf2Summary, Error> {
    let s = inspect_uf2(bytes)?;
    if s.family_ids.len() != 1 || !s.family_ids.contains(&family) {
        return Err(Error::InvalidUf2(format!(
            "family ids {:x?} do not match expected {family:#x}",
            s.family_ids
        )));
    }
    // inspect only records families that are present; check none are missing.
    let all = bytes
        .chunks_exact(BLOCK)
        .all(|b| u32_at(b, 8) & FLAG_FAMILY != 0);
    if !all {
        return Err(Error::InvalidUf2("some blocks lack a family id".into()));
    }
    Ok(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FlashOutcome {
    Rebooted,
    CopiedStillMounted,
}

fn wait_gone(vol: &Path, settle: Duration) -> bool {
    let start = Instant::now();
    loop {
        if !vol.exists() {
            return true;
        }
        if start.elapsed() >= settle {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50).min(settle));
    }
}

/// Validate and copy `file` onto the bootloader volume. The device reboots
/// mid-copy, so an I/O error followed by the volume vanishing is success.
pub fn flash(file: &Path, volume: &BootVolume, settle: Duration) -> Result<FlashOutcome, Error> {
    let bytes = std::fs::read(file)?;
    validate_uf2(&bytes, NRF52840_FAMILY)?;
    let name = file
        .file_name()
        .ok_or_else(|| Error::InvalidUf2("file has no name".into()))?;
    let dest = volume.path.join(name);
    match std::fs::copy(file, &dest) {
        Ok(_) => Ok(if wait_gone(&volume.path, settle) {
            FlashOutcome::Rebooted
        } else {
            FlashOutcome::CopiedStillMounted
        }),
        Err(e) => {
            if wait_gone(&volume.path, settle) {
                Ok(FlashOutcome::Rebooted)
            } else {
                Err(Error::CopyFailed(e.to_string()))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UsbDevice {
    pub name: String,
    pub manufacturer: Option<String>,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub serial: Option<String>,
}

fn parse_hex_id(v: &serde_json::Value) -> Option<u16> {
    let s = v.as_str()?.split_whitespace().next()?;
    u16::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

fn walk(items: &[serde_json::Value], out: &mut Vec<UsbDevice>) {
    for it in items {
        let vendor_id = it.get("vendor_id").and_then(parse_hex_id);
        let product_id = it.get("product_id").and_then(parse_hex_id);
        if vendor_id.is_some() || product_id.is_some() {
            let s = |k: &str| it.get(k).and_then(|v| v.as_str()).map(str::to_string);
            out.push(UsbDevice {
                name: s("_name").unwrap_or_default(),
                manufacturer: s("manufacturer"),
                vendor_id,
                product_id,
                serial: s("serial_num"),
            });
        }
        if let Some(children) = it.get("_items").and_then(|v| v.as_array()) {
            walk(children, out);
        }
    }
}

pub fn parse_system_profiler_usb(json: &str) -> Result<Vec<UsbDevice>, Error> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let buses = v
        .get("SPUSBDataType")
        .and_then(|b| b.as_array())
        .ok_or_else(|| Error::Profiler("missing SPUSBDataType".into()))?;
    let mut out = Vec::new();
    walk(buses, &mut out);
    Ok(out)
}

/// macOS only: runs `system_profiler SPUSBDataType -json`.
pub fn usb_devices() -> Result<Vec<UsbDevice>, Error> {
    let o = std::process::Command::new("system_profiler")
        .args(["SPUSBDataType", "-json"])
        .output()?;
    if !o.status.success() {
        return Err(Error::Profiler(format!("exit status {}", o.status)));
    }
    parse_system_profiler_usb(&String::from_utf8_lossy(&o.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "UF2 Bootloader 0.6.1 lib/nrfx (v2.0.0) lib/tinyusb (0.10.1-293-gaf8e5a90) lib/uf2 (remotes/origin/configupdate-9-gadbb8c7)\nModel: Seeed XIAO nRF52840\nBoard-ID: Seeed_XIAO_nRF52840_Sense\nSoftDevice: S140 version 7.3.0\nDate: Nov 12 2021\n";
    // Locally downloaded CI builds (firmware/ is not committed); tests using them skip if absent.
    const FW: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../firmware/studio-2e65410/"
    );

    fn block(family: Option<u32>, n: u32, total: u32) -> Vec<u8> {
        let mut b = vec![0u8; 512];
        let put =
            |b: &mut Vec<u8>, off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut b, 0, MAGIC0);
        put(&mut b, 4, MAGIC1);
        put(&mut b, 8, if family.is_some() { FLAG_FAMILY } else { 0 });
        put(&mut b, 12, 0x1000 + n * 256);
        put(&mut b, 16, 256);
        put(&mut b, 20, n);
        put(&mut b, 24, total);
        put(&mut b, 28, family.unwrap_or(0));
        put(&mut b, 508, MAGIC_END);
        b
    }

    fn image(family: u32, n: u32) -> Vec<u8> {
        (0..n).flat_map(|i| block(Some(family), i, n)).collect()
    }

    #[test]
    fn info_parse() {
        let i = parse_info(INFO);
        assert!(i.bootloader.unwrap().starts_with("UF2 Bootloader 0.6.1"));
        assert_eq!(i.model.as_deref(), Some("Seeed XIAO nRF52840"));
        assert_eq!(i.board_id.as_deref(), Some("Seeed_XIAO_nRF52840_Sense"));
    }

    fn fake_root() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("Macintosh HD")).unwrap();
        let v = d.path().join("XIAO-SENSE");
        std::fs::create_dir(&v).unwrap();
        std::fs::write(v.join("INFO_UF2.TXT"), INFO).unwrap();
        d
    }

    #[test]
    fn finds_volumes() {
        let d = fake_root();
        let v = find_bootloader_volumes(d.path());
        assert_eq!(v.len(), 1);
        assert!(v[0].path.ends_with("XIAO-SENSE"));
        assert!(find_bootloader_volumes(&d.path().join("nope")).is_empty());
    }

    #[test]
    fn waits() {
        let d = fake_root();
        let ms = Duration::from_millis(10);
        assert!(wait_for_volume(d.path(), ms * 5, ms).is_some());
        let e = tempfile::tempdir().unwrap();
        assert!(wait_for_volume(e.path(), ms * 5, ms).is_none());
    }

    #[test]
    fn uf2_valid_and_invalid() {
        let img = image(NRF52840_FAMILY, 3);
        let s = validate_uf2(&img, NRF52840_FAMILY).unwrap();
        assert_eq!((s.blocks, s.payload_bytes), (3, 768));
        assert!(validate_uf2(&image(0x1234, 2), NRF52840_FAMILY).is_err());
        let mut bad = img.clone();
        bad[0] = 0;
        assert!(inspect_uf2(&bad).is_err());
        assert!(inspect_uf2(&img[..700]).is_err());
        assert!(inspect_uf2(&[]).is_err());
        let mut nofam = image(NRF52840_FAMILY, 1);
        nofam.extend(block(None, 1, 2));
        assert!(validate_uf2(&nofam, NRF52840_FAMILY).is_err());
    }

    #[test]
    fn real_firmware() {
        for side in ["left", "right"] {
            let p = format!("{FW}totem_{side}-seeeduino_xiao_ble-zmk.uf2");
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let s = validate_uf2(&bytes, NRF52840_FAMILY).unwrap();
            assert!(s.blocks > 0);
        }
    }

    #[test]
    fn flash_to_temp_dir() {
        let d = fake_root();
        let vol = find_bootloader_volumes(d.path()).remove(0);
        let f = tempfile::tempdir().unwrap();
        let fw = f.path().join("fw.uf2");
        std::fs::write(&fw, image(NRF52840_FAMILY, 2)).unwrap();
        let out = flash(&fw, &vol, Duration::from_millis(100)).unwrap();
        assert_eq!(out, FlashOutcome::CopiedStillMounted);
        assert!(vol.path.join("fw.uf2").exists());
        // Wrong family refuses to copy.
        let bad = f.path().join("bad.uf2");
        std::fs::write(&bad, image(1, 1)).unwrap();
        assert!(flash(&bad, &vol, Duration::from_millis(10)).is_err());
        assert!(!vol.path.join("bad.uf2").exists());
    }

    #[test]
    fn profiler_fixture() {
        let j = r#"{"SPUSBDataType":[{"_name":"USB31Bus","_items":[
          {"_name":"Hub","vendor_id":"0x05ac  (Apple Inc.)","product_id":"0x1234",
           "_items":[{"_name":"KBD","manufacturer":"Acme","vendor_id":"0x1d50","product_id":"0x615e","serial_num":"FAKE0001"}]}]}]}"#;
        let d = parse_system_profiler_usb(j).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].vendor_id, Some(0x05ac));
        assert_eq!(d[1].name, "KBD");
        assert_eq!(d[1].product_id, Some(0x615e));
        assert_eq!(d[1].serial.as_deref(), Some("FAKE0001"));
        assert_eq!(d[1].manufacturer.as_deref(), Some("Acme"));
        assert!(parse_system_profiler_usb("{}").is_err());
    }

    #[test]
    fn live_usb_does_not_error() {
        if cfg!(target_os = "macos") {
            usb_devices().unwrap();
        }
    }
}
