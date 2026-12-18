//! Which USB serial belongs to which half. Stored outside the repo, never printed.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use zmk_studio::{ZMK_PID, ZMK_VID};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Halves {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
}

impl Halves {
    pub fn get(&self, side: Side) -> Option<&str> {
        match side {
            Side::Left => self.left.as_deref(),
            Side::Right => self.right.as_deref(),
        }
    }

    pub fn set(&mut self, side: Side, serial: String) {
        match side {
            Side::Left => self.left = Some(serial),
            Side::Right => self.right = Some(serial),
        }
    }

    /// Which side a serial belongs to, if registered.
    pub fn side_of(&self, serial: &str) -> Option<Side> {
        [Side::Left, Side::Right]
            .into_iter()
            .find(|s| self.get(*s) == Some(serial))
    }
}

pub fn config_dir() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("TOTEM_CONFIG_DIR") {
        return Ok(PathBuf::from(d));
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".config/totem"))
}

pub fn halves_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("halves.json"))
}

pub fn load(path: &Path) -> Result<Halves> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s)
            .with_context(|| format!("{} is not valid JSON", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Halves::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

pub fn save(path: &Path, h: &Halves) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(h)? + "\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn is_zmk(d: &uf2_flash::UsbDevice) -> bool {
    d.vendor_id == Some(ZMK_VID) && d.product_id == Some(ZMK_PID)
}

pub fn zmk_devices() -> Result<Vec<uf2_flash::UsbDevice>> {
    Ok(uf2_flash::usb_devices()?
        .into_iter()
        .filter(is_zmk)
        .collect())
}

/// `totem halves register <side>`
pub fn register(side: Side) -> Result<()> {
    let devs = zmk_devices()?;
    let dev = match devs.as_slice() {
        [d] => d,
        [] => bail!(
            "no ZMK keyboard found on USB; plug in just the {} half",
            side.name()
        ),
        many => bail!(
            "{} ZMK keyboards are on USB; unplug the other half so exactly one is connected",
            many.len()
        ),
    };
    let Some(serial) = dev.serial.clone().filter(|s| !s.is_empty()) else {
        bail!("the keyboard on USB doesn't expose a serial number, so it can't be registered");
    };
    let path = halves_path()?;
    let mut h = load(&path)?;
    if h.get(side.other()) == Some(serial.as_str()) {
        bail!(
            "this keyboard is already registered as the {} half; plug in the {} half instead",
            side.other().name(),
            side.name()
        );
    }
    h.set(side, serial);
    save(&path, &h)?;
    println!("registered {} half", side.name());
    Ok(())
}

pub fn list() -> Result<()> {
    let path = halves_path()?;
    let h = load(&path)?;
    for side in [Side::Left, Side::Right] {
        let state = if h.get(side).is_some() {
            "registered"
        } else {
            "not registered"
        };
        println!("{}: {state}", side.name());
    }
    if h.left.is_none() || h.right.is_none() {
        println!(
            "register with: totem halves register <left|right> (with only that half plugged in)"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_in_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/halves.json");
        assert_eq!(load(&path).unwrap(), Halves::default());
        let mut h = Halves::default();
        h.set(Side::Left, "AAA".into());
        save(&path, &h).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back.get(Side::Left), Some("AAA"));
        assert_eq!(back.get(Side::Right), None);
        h.set(Side::Right, "BBB".into());
        save(&path, &h).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back.side_of("BBB"), Some(Side::Right));
        assert_eq!(back.side_of("AAA"), Some(Side::Left));
        assert_eq!(back.side_of("CCC"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
    }

    #[test]
    fn bad_json_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("halves.json");
        std::fs::write(&path, "{nope").unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn zmk_filter() {
        let d = uf2_flash::UsbDevice {
            name: "Totem".into(),
            manufacturer: None,
            vendor_id: Some(0x1D50),
            product_id: Some(0x615E),
            serial: None,
        };
        assert!(is_zmk(&d));
        let mut o = d.clone();
        o.vendor_id = Some(0x2886);
        assert!(!is_zmk(&o));
    }
}
