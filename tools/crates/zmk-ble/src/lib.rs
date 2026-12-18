//! Read the battery levels of a ZMK split keyboard over Bluetooth LE.
//!
//! The keyboard is normally already connected to the host as a Bluetooth HID
//! device, so it does not advertise. On macOS we therefore ask CoreBluetooth
//! for peripherals the system already has connected (btleplug's
//! `retrieve_peripherals` with the Battery Service UUID), and only fall back to
//! a filtered scan if that finds nothing.
//!
//! ZMK exposes the central half's level as the standard Battery Level
//! characteristic (0x2A19) with no User Description. With
//! `CONFIG_ZMK_SPLIT_BLE_CENTRAL_BATTERY_LEVEL_PROXY` the central adds one more
//! Battery Level characteristic per peripheral, in a second Battery Service
//! instance, each with a User Description (0x2901) of `"Peripheral <index>"`.
//!
//! Known limitation: btleplug's CoreBluetooth backend keys services by UUID,
//! so two Battery Service instances on one device may collapse into one and the
//! proxied peripheral reading may not be visible. See the crate docs/README of
//! the caller for the follow-up.
//!
//! This crate only ever reads; it never writes, pairs or disconnects.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use btleplug::api::{
    Central, CentralState, Manager as _, Peripheral as _, RetrievePeripheralsOptions, ScanFilter,
};
use btleplug::platform::{Manager, Peripheral};
use serde::Serialize;
use uuid::Uuid;

/// Battery Service.
pub const BATTERY_SERVICE: Uuid = Uuid::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
/// Battery Level characteristic.
pub const BATTERY_LEVEL: Uuid = Uuid::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
/// Characteristic User Description descriptor.
pub const USER_DESCRIPTION: Uuid = Uuid::from_u128(0x00002901_0000_1000_8000_00805f9b34fb);

/// One battery level, with the label from the User Description descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BatteryReading {
    /// Descriptor text such as "Peripheral 0". `None` means no descriptor,
    /// which for ZMK is the central half's own battery.
    pub label: Option<String>,
    pub percent: u8,
}

impl BatteryReading {
    /// Human-friendly name: unlabelled readings are the central half.
    pub fn display_label(&self) -> &str {
        self.label.as_deref().unwrap_or("Central")
    }
}

/// A keyboard and its battery readings, central first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyboardBattery {
    pub name: String,
    pub readings: Vec<BatteryReading>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no Bluetooth adapter found")]
    NoAdapter,
    #[error("Bluetooth is powered off or unavailable")]
    PoweredOff,
    #[error("no keyboard matching {0:?} found (is it connected?)")]
    NotFound(String),
    #[error("timed out talking to the keyboard")]
    Timeout,
    /// macOS never answered the first Bluetooth call. This is what happens when the app
    /// that launched us (e.g. WezTerm, Terminal.app) doesn't declare Bluetooth use in its
    /// Info.plist: macOS can't ask for permission, so the call just hangs.
    #[error(
        "macOS didn't let this program use Bluetooth. The terminal it runs in probably doesn't declare Bluetooth use \
         (WezTerm and Terminal.app don't; iTerm and Ghostty do), so macOS can't ask for permission. \
         Run it from iTerm or Ghostty, or use the ZMK Battery Bar app"
    )]
    BluetoothBlocked,
    #[error(
        "Bluetooth permission denied (allow your terminal under System Settings > Privacy & Security > Bluetooth)"
    )]
    PermissionDenied,
    #[error("keyboard has no readable battery level")]
    NoBattery,
    #[error("bluetooth error: {0}")]
    Ble(String),
}

impl From<btleplug::Error> for Error {
    fn from(e: btleplug::Error) -> Self {
        match e {
            btleplug::Error::PermissionDenied => Error::PermissionDenied,
            btleplug::Error::TimedOut(_) => Error::Timeout,
            other => Error::Ble(other.to_string()),
        }
    }
}

// ---------- pure logic ----------

/// Parse a Battery Level value: first byte, 0..=100.
pub fn parse_level(bytes: &[u8]) -> Option<u8> {
    bytes.first().copied().filter(|p| *p <= 100)
}

/// Parse a Characteristic User Description value (UTF-8, trimmed).
pub fn parse_user_description(bytes: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(bytes);
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!s.is_empty()).then(|| s.to_string())
}

/// Case-insensitive substring match of a device name.
pub fn name_matches(name: &str, needle: &str) -> bool {
    name.to_lowercase().contains(&needle.to_lowercase())
}

/// Order readings: central (no label, or label "Central") first, then the
/// rest by label, using natural order so "Peripheral 2" < "Peripheral 10".
pub fn order_readings(mut readings: Vec<BatteryReading>) -> Vec<BatteryReading> {
    fn key(r: &BatteryReading) -> (u8, String, u64) {
        match r.label.as_deref() {
            None => (0, String::new(), 0),
            Some(l) if l.eq_ignore_ascii_case("central") => (0, String::new(), 0),
            Some(l) => {
                let digits: String = l
                    .chars()
                    .rev()
                    .take_while(char::is_ascii_digit)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let n = digits.parse().unwrap_or(0);
                (1, l[..l.len() - digits.len()].to_string(), n)
            }
        }
    }
    readings.sort_by_key(key);
    readings
}

// ---------- BLE ----------

/// Progress tracing, printed to stderr when `ZMK_BLE_DEBUG` is set, so a
/// stalled read shows which step it stopped at.
macro_rules! trace {
    ($($arg:tt)*) => {
        if std::env::var_os("ZMK_BLE_DEBUG").is_some() {
            eprintln!("zmk-ble: {}", format!($($arg)*));
        }
    };
}

async fn find_keyboard(
    adapter: &impl Central<Peripheral = Peripheral>,
    needle: &str,
    deadline: Instant,
) -> Result<(Peripheral, String), Error> {
    // 1. Peripherals the system already has connected (the normal case).
    let opts = RetrievePeripheralsOptions {
        identifiers: None,
        services: Some(vec![BATTERY_SERVICE]),
    };
    trace!("asking macOS for connected devices with the Battery Service");
    match adapter.retrieve_peripherals(opts).await {
        Ok(list) => {
            trace!("macOS returned {} connected device(s)", list.len());
            if let Some(found) = pick(&list, needle).await {
                return Ok(found);
            }
        }
        Err(btleplug::Error::NotSupported(_)) => {}
        Err(e) => return Err(e.into()),
    }
    // 2. Fall back to a filtered scan until the deadline.
    trace!("not among connected devices; scanning");
    adapter
        .start_scan(ScanFilter {
            services: vec![BATTERY_SERVICE],
        })
        .await?;
    let result = loop {
        let list = adapter.peripherals().await?;
        if let Some(found) = pick(&list, needle).await {
            break Ok(found);
        }
        if Instant::now() >= deadline {
            break Err(Error::NotFound(needle.to_string()));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    let _ = adapter.stop_scan().await;
    result
}

async fn pick(list: &[Peripheral], needle: &str) -> Option<(Peripheral, String)> {
    for p in list {
        if let Ok(Some(props)) = p.properties().await {
            let name = props.local_name.unwrap_or_default();
            if name_matches(&name, needle) {
                return Some((p.clone(), name));
            }
        }
    }
    None
}

async fn read_all(p: &Peripheral) -> Result<Vec<BatteryReading>, Error> {
    // Connecting to a device the system already holds just attaches this
    // process to it. We deliberately never disconnect: the keyboard is the
    // user's live HID device.
    if !p.is_connected().await.unwrap_or(false) {
        trace!("connecting");
        p.connect().await?;
    }
    trace!("discovering services");
    p.discover_services().await?;
    trace!("{} service(s) found", p.services().len());
    let mut readings = Vec::new();
    for service in p.services() {
        if service.uuid != BATTERY_SERVICE {
            continue;
        }
        for c in service
            .characteristics
            .iter()
            .filter(|c| c.uuid == BATTERY_LEVEL)
        {
            let Some(percent) = parse_level(&p.read(c).await?) else {
                continue;
            };
            let mut label = None;
            for d in c.descriptors.iter().filter(|d| d.uuid == USER_DESCRIPTION) {
                if let Ok(bytes) = p.read_descriptor(d).await {
                    label = parse_user_description(&bytes);
                }
            }
            readings.push(BatteryReading { label, percent });
        }
    }
    if readings.is_empty() {
        return Err(Error::NoBattery);
    }
    Ok(order_readings(readings))
}

async fn run(
    name_contains: &str,
    deadline: Instant,
    started: Arc<AtomicBool>,
) -> Result<KeyboardBattery, Error> {
    trace!("starting Bluetooth manager");
    let manager = Manager::new().await?;
    let adapter = manager
        .adapters()
        .await?
        .into_iter()
        .next()
        .ok_or(Error::NoAdapter)?;
    let state = adapter.adapter_state().await;
    trace!("adapter state: {state:?}");
    started.store(true, Ordering::SeqCst);
    if let Ok(CentralState::PoweredOff) = state {
        return Err(Error::PoweredOff);
    }
    let (p, name) = find_keyboard(&adapter, name_contains, deadline).await?;
    trace!("found {name}");
    let readings = read_all(&p).await?;
    Ok(KeyboardBattery { name, readings })
}

/// Find a keyboard whose name contains `name_contains` and read its batteries.
pub async fn read_batteries(
    name_contains: &str,
    timeout: Duration,
) -> Result<KeyboardBattery, Error> {
    let deadline = Instant::now() + timeout;
    let started = Arc::new(AtomicBool::new(false));
    tokio::time::timeout(timeout, run(name_contains, deadline, started.clone()))
        .await
        .map_err(|_| {
            if started.load(Ordering::SeqCst) {
                Error::Timeout
            } else {
                Error::BluetoothBlocked
            }
        })?
}

/// Blocking wrapper that builds a tokio runtime.
pub fn read_batteries_blocking(
    name_contains: &str,
    timeout: Duration,
) -> Result<KeyboardBattery, Error> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Ble(e.to_string()))?
        .block_on(read_batteries(name_contains, timeout))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(label: Option<&str>, percent: u8) -> BatteryReading {
        BatteryReading {
            label: label.map(String::from),
            percent,
        }
    }

    #[test]
    fn level_parsing() {
        assert_eq!(parse_level(&[87]), Some(87));
        assert_eq!(parse_level(&[100, 1]), Some(100));
        assert_eq!(parse_level(&[101]), None);
        assert_eq!(parse_level(&[]), None);
    }

    #[test]
    fn description_parsing() {
        assert_eq!(
            parse_user_description(b"Peripheral 0"),
            Some("Peripheral 0".into())
        );
        assert_eq!(
            parse_user_description(b"Central\0\0"),
            Some("Central".into())
        );
        assert_eq!(parse_user_description(b"  \0"), None);
        assert_eq!(parse_user_description(b""), None);
    }

    #[test]
    fn names() {
        assert!(name_matches("TOTEM", "totem"));
        assert!(!name_matches("Magic Keyboard", "totem"));
    }

    #[test]
    fn central_first_then_natural() {
        let out = order_readings(vec![
            r(Some("Peripheral 10"), 3),
            r(Some("Peripheral 2"), 4),
            r(None, 90),
        ]);
        let labels: Vec<_> = out.iter().map(|x| x.label.as_deref()).collect();
        assert_eq!(labels, [None, Some("Peripheral 2"), Some("Peripheral 10")]);
        assert_eq!(out[0].display_label(), "Central");
        let out = order_readings(vec![r(Some("Peripheral 0"), 1), r(Some("Central"), 2)]);
        assert_eq!(out[0].percent, 2);
    }
}
