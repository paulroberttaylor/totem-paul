//! `totem flash`: write firmware to a half in bootloader mode, with guard rails.

use crate::firmware::newest_uf2;
use crate::halves::{Halves, Side, halves_path, is_zmk, load, zmk_devices};
use anyhow::{Result, bail};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uf2_flash::{BootVolume, NRF52840_FAMILY, UsbDevice};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    Is(Side),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Proceed,
    Refuse(String),
    Confirm(String),
}

fn looks_like_bootloader(d: &UsbDevice) -> bool {
    let text = format!(
        "{} {}",
        d.name,
        d.manufacturer.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    ["xiao", "seeed", "adafruit", "nrf52", "uf2", "bootloader"]
        .iter()
        .any(|k| text.contains(k))
}

/// Work out which half is in bootloader mode from the USB devices present.
pub fn identify(devices: &[UsbDevice], halves: &Halves) -> Identity {
    devices
        .iter()
        .filter(|d| !is_zmk(d) && looks_like_bootloader(d))
        .filter_map(|d| d.serial.as_deref())
        .find_map(|s| halves.side_of(s))
        .map_or(Identity::Unknown, Identity::Is)
}

pub fn decide(target: Side, id: Identity, force: bool) -> Decision {
    match id {
        Identity::Is(s) if s == target => Decision::Proceed,
        Identity::Is(s) => {
            if force {
                Decision::Proceed
            } else {
                Decision::Refuse(format!(
                    "the half in bootloader mode is registered as the {} half, but you asked to flash the {} half. \
                     Double-press reset on the {} half instead (or use --force).",
                    s.name(),
                    target.name(),
                    target.name()
                ))
            }
        }
        Identity::Unknown => {
            if force {
                Decision::Proceed
            } else {
                Decision::Confirm(format!(
                    "WARNING: can't tell which half is in bootloader mode (halves not registered, or the bootloader doesn't \
                     show a serial). Flashing the wrong firmware to a half leaves it running the other half's code.\n\
                     Is this the {} half? [y/N] ",
                    target.name()
                ))
            }
        }
    }
}

fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub struct Args {
    pub side: Side,
    pub file: Option<PathBuf>,
    pub force: bool,
    pub timeout: u64,
}

pub fn run(repo: &Path, a: &Args) -> Result<i32> {
    let file = match &a.file {
        Some(f) => f.clone(),
        None => match newest_uf2(repo, a.side) {
            Some(f) => f,
            None => bail!(
                "no totem_{}-*.uf2 found under {}/firmware/*/ (run `totem firmware fetch`, or pass --file)",
                a.side.name(),
                repo.display()
            ),
        },
    };
    let bytes = std::fs::read(&file)?;
    let summary = uf2_flash::validate_uf2(&bytes, NRF52840_FAMILY)?;
    println!(
        "Firmware: {} ({} blocks, {} bytes, nRF52840 UF2 ok)",
        file.display(),
        summary.blocks,
        summary.payload_bytes
    );
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if !name.contains(a.side.name()) {
        println!(
            "WARNING: the file name doesn't mention \"{}\"; make sure this is the {} half's firmware.",
            a.side.name(),
            a.side.name()
        );
    }
    println!(
        "\nPlug in the {} half by USB and DOUBLE-PRESS its reset button.\nWaiting up to {} s for the bootloader drive ...",
        a.side.name(),
        a.timeout
    );
    let Some(vol) = uf2_flash::wait_for_volume(
        Path::new("/Volumes"),
        Duration::from_secs(a.timeout),
        Duration::from_millis(500),
    ) else {
        eprintln!(
            "No bootloader drive appeared within {} s; nothing was flashed.",
            a.timeout
        );
        return Ok(1);
    };
    println!(
        "Bootloader drive: {} ({})",
        vol.path.display(),
        vol.info.model.as_deref().unwrap_or("unknown model")
    );
    let halves = halves_path().and_then(|p| load(&p)).unwrap_or_default();
    let devices = uf2_flash::usb_devices().unwrap_or_default();
    match decide(a.side, identify(&devices, &halves), a.force) {
        Decision::Proceed => {}
        Decision::Refuse(why) => {
            eprintln!("Refusing: {why}");
            return Ok(1);
        }
        Decision::Confirm(prompt) => {
            if !confirm(&prompt)? {
                eprintln!("Cancelled; nothing was flashed.");
                return Ok(1);
            }
        }
    }
    println!("Flashing the {} half ...", a.side.name());
    flash_and_report(&file, &vol)
}

fn flash_and_report(file: &Path, vol: &BootVolume) -> Result<i32> {
    match uf2_flash::flash(file, vol, Duration::from_secs(10))? {
        uf2_flash::FlashOutcome::Rebooted => {
            println!("Done: the half rebooted into the new firmware.")
        }
        uf2_flash::FlashOutcome::CopiedStillMounted => {
            println!(
                "Copied, but the drive is still mounted; the half may not have rebooted. Check `totem status`."
            );
        }
    }
    print!("Waiting up to 15 s for the keyboard to reappear on USB ... ");
    std::io::stdout().flush()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if zmk_devices().is_ok_and(|d| !d.is_empty()) {
            println!("it's back.");
            return Ok(0);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    println!("not seen on USB (normal if it's now running on Bluetooth only).");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, vid: u16, pid: u16, serial: Option<&str>) -> UsbDevice {
        UsbDevice {
            name: name.into(),
            manufacturer: None,
            vendor_id: Some(vid),
            product_id: Some(pid),
            serial: serial.map(String::from),
        }
    }

    fn halves() -> Halves {
        Halves {
            left: Some("L-SERIAL".into()),
            right: Some("R-SERIAL".into()),
        }
    }

    #[test]
    fn identifies_bootloader_device() {
        let devs = vec![
            dev("Keyboard Hub", 0x05ac, 0x1234, Some("L-SERIAL")),
            dev("XIAO nRF52840", 0x2886, 0x0045, Some("R-SERIAL")),
        ];
        // The hub isn't a bootloader-looking device, so only the XIAO counts.
        assert_eq!(identify(&devs, &halves()), Identity::Is(Side::Right));
    }

    #[test]
    fn zmk_device_does_not_count_as_bootloader() {
        let devs = vec![dev("Totem", 0x1D50, 0x615E, Some("L-SERIAL"))];
        assert_eq!(identify(&devs, &halves()), Identity::Unknown);
    }

    #[test]
    fn unknown_when_unregistered_or_no_serial() {
        let devs = vec![dev("XIAO nRF52840", 0x2886, 0x0045, None)];
        assert_eq!(identify(&devs, &halves()), Identity::Unknown);
        let devs = vec![dev("XIAO nRF52840", 0x2886, 0x0045, Some("OTHER"))];
        assert_eq!(identify(&devs, &halves()), Identity::Unknown);
        assert_eq!(identify(&devs, &Halves::default()), Identity::Unknown);
    }

    #[test]
    fn decisions() {
        assert_eq!(
            decide(Side::Left, Identity::Is(Side::Left), false),
            Decision::Proceed
        );
        assert!(matches!(
            decide(Side::Left, Identity::Is(Side::Right), false),
            Decision::Refuse(_)
        ));
        assert_eq!(
            decide(Side::Left, Identity::Is(Side::Right), true),
            Decision::Proceed
        );
        assert!(matches!(
            decide(Side::Left, Identity::Unknown, false),
            Decision::Confirm(p) if p.contains("left")
        ));
        assert_eq!(
            decide(Side::Right, Identity::Unknown, true),
            Decision::Proceed
        );
    }
}
