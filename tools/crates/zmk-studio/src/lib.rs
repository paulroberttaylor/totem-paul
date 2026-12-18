//! Client for the ZMK Studio RPC protocol over USB serial (CDC-ACM).
//!
//! * Protobuf messages: vendored from `zmkfirmware/zmk-studio-messages` (see `proto/README.md`).
//! * Framing: see [`framing`] (SOF 0xAB / ESC 0xAC / EOF 0xAD).
//! * Request flow mirrors `zmk-studio-ts-client` `src/index.ts` (`call_rpc`): every request carries
//!   a `request_id` (counter starting at 0); the reply is a `RequestResponse` with the same id;
//!   `Notification`s may arrive at any time and are not replies. A `meta` response carries
//!   `no_response` or `simple_error` (e.g. `UNLOCK_REQUIRED`).
//! * Firmware (zmk v0.3.0 `app/src/studio/`): handlers marked SECURED return `UNLOCK_REQUIRED` while
//!   the device is locked. Unsecured: `core.get_device_info`, `core.get_lock_state`,
//!   `behaviors.list_all_behaviors`. Everything else (`get_behavior_details`, all keymap
//!   requests, `reset_settings`) is secured.

pub mod framing;
pub mod keycodes;
mod keycodes_table;

pub use keycodes::{keycode_to_usage, usage_to_keycode};

/// Generated protobuf types, laid out as `proto::zmk::{studio,core,keymap,behaviors,meta}`.
#[allow(clippy::all, clippy::pedantic, missing_docs)]
pub mod proto {
    pub mod zmk {
        pub mod studio {
            include!(concat!(env!("OUT_DIR"), "/zmk.studio.rs"));
        }
        pub mod core {
            include!(concat!(env!("OUT_DIR"), "/zmk.core.rs"));
        }
        pub mod keymap {
            include!(concat!(env!("OUT_DIR"), "/zmk.keymap.rs"));
        }
        pub mod behaviors {
            include!(concat!(env!("OUT_DIR"), "/zmk.behaviors.rs"));
        }
        pub mod meta {
            include!(concat!(env!("OUT_DIR"), "/zmk.meta.rs"));
        }
    }
}

use prost::Message;
use proto::zmk::{behaviors, core, keymap, meta, studio};
use std::io::{ErrorKind, Read, Write};
use std::time::Duration;

/// USB vendor id used by ZMK devices (pid.codes).
pub const ZMK_VID: u16 = 0x1D50;
/// USB product id used by ZMK devices.
pub const ZMK_PID: u16 = 0x615E;
/// Default serial read/write timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serial port error: {0}")]
    Serial(#[from] serialport::Error),
    #[error("framing error: {0}")]
    Framing(String),
    #[error("protobuf decode error: {0}")]
    Decode(#[from] prost::DecodeError),
    #[error("unexpected response: {0}")]
    UnexpectedResponse(String),
    #[error("device is locked (unlock it on the keyboard first)")]
    Locked,
    #[error("timed out waiting for the device")]
    Timeout,
    #[error("no ZMK device with Studio found")]
    NoDevice,
    #[error("device sent no response")]
    NoResponse,
    #[error("device reported meta error: {0:?}")]
    Meta(meta::ErrorConditions),
    #[error("device rejected the request: {0}")]
    Rejected(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockState {
    Locked,
    Unlocked,
}

/// Find serial ports belonging to ZMK USB devices (VID 0x1D50, PID 0x615E).
/// On macOS each device shows up as both `/dev/cu.*` and `/dev/tty.*`; only `cu` is returned.
pub fn find_ports() -> Result<Vec<String>, Error> {
    let mut v: Vec<String> = serialport::available_ports()?
        .into_iter()
        .filter(|p| {
            matches!(&p.port_type, serialport::SerialPortType::UsbPort(u)
                if u.vid == ZMK_VID && u.pid == ZMK_PID)
        })
        .map(|p| p.port_name)
        .filter(|n| !n.contains("/tty."))
        .collect();
    v.sort();
    Ok(v)
}

pub struct Client<T: Read + Write> {
    transport: T,
    decoder: framing::Decoder,
    next_id: u32,
    notifications: Vec<studio::Notification>,
}

impl Client<Box<dyn serialport::SerialPort>> {
    /// Open the first ZMK USB serial port found.
    pub fn open_auto() -> Result<Self, Error> {
        let ports = find_ports()?;
        let first = ports.first().ok_or(Error::NoDevice)?;
        Self::open(first)
    }

    /// Open a specific serial port, e.g. `/dev/cu.usbmodem101`.
    pub fn open(path: &str) -> Result<Self, Error> {
        // The baud rate is irrelevant for CDC-ACM; the TS client uses 12500.
        let mut port = serialport::new(path, 115_200)
            .timeout(DEFAULT_TIMEOUT)
            .open()?;
        // Some CDC-ACM stacks only transmit once DTR is asserted.
        let _ = port.write_data_terminal_ready(true);
        Ok(Self::new(port))
    }
}

impl<T: Read + Write> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            decoder: framing::Decoder::new(),
            next_id: 0,
            notifications: Vec::new(),
        }
    }

    /// Notifications received while waiting for responses (drained).
    pub fn take_notifications(&mut self) -> Vec<studio::Notification> {
        std::mem::take(&mut self.notifications)
    }

    fn read_frame(&mut self) -> Result<Vec<u8>, Error> {
        let mut byte = [0u8; 1];
        loop {
            match self.transport.read(&mut byte) {
                Ok(0) => {
                    return Err(Error::Io(std::io::Error::new(
                        ErrorKind::UnexpectedEof,
                        "transport closed",
                    )));
                }
                Ok(_) => {
                    if let Some(frame) = self.decoder.push(byte[0])? {
                        return Ok(frame);
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    self.decoder.reset();
                    return Err(Error::Timeout);
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn call(
        &mut self,
        subsystem: studio::request::Subsystem,
    ) -> Result<studio::request_response::Subsystem, Error> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let req = studio::Request {
            request_id: id,
            subsystem: Some(subsystem),
        };
        let bytes = framing::encode(&req.encode_to_vec());
        self.transport.write_all(&bytes).map_err(map_io)?;
        self.transport.flush().map_err(map_io)?;

        loop {
            let frame = self.read_frame()?;
            let resp = studio::Response::decode(frame.as_slice())?;
            match resp.r#type {
                Some(studio::response::Type::Notification(n)) => self.notifications.push(n),
                Some(studio::response::Type::RequestResponse(rr)) => {
                    if rr.request_id != id {
                        if rr.request_id < id {
                            continue; // stale reply to an earlier (timed-out) request
                        }
                        return Err(Error::UnexpectedResponse(format!(
                            "request id mismatch: sent {id}, got {}",
                            rr.request_id
                        )));
                    }
                    return match rr.subsystem {
                        Some(studio::request_response::Subsystem::Meta(m)) => {
                            Err(match m.response_type {
                                Some(meta::response::ResponseType::NoResponse(_)) => {
                                    Error::NoResponse
                                }
                                Some(meta::response::ResponseType::SimpleError(e)) => {
                                    match meta::ErrorConditions::try_from(e) {
                                        Ok(meta::ErrorConditions::UnlockRequired) => Error::Locked,
                                        Ok(c) => Error::Meta(c),
                                        Err(_) => Error::UnexpectedResponse(format!(
                                            "unknown meta error {e}"
                                        )),
                                    }
                                }
                                None => Error::UnexpectedResponse("empty meta response".into()),
                            })
                        }
                        Some(s) => Ok(s),
                        None => Err(Error::UnexpectedResponse("empty response".into())),
                    };
                }
                None => return Err(Error::UnexpectedResponse("empty frame".into())),
            }
        }
    }

    fn core(
        &mut self,
        r: core::request::RequestType,
    ) -> Result<core::response::ResponseType, Error> {
        let req = core::Request {
            request_type: Some(r),
        };
        match self.call(studio::request::Subsystem::Core(req))? {
            studio::request_response::Subsystem::Core(core::Response {
                response_type: Some(r),
            }) => Ok(r),
            other => Err(unexpected("core", &other)),
        }
    }

    fn keymap(
        &mut self,
        r: keymap::request::RequestType,
    ) -> Result<keymap::response::ResponseType, Error> {
        let req = keymap::Request {
            request_type: Some(r),
        };
        match self.call(studio::request::Subsystem::Keymap(req))? {
            studio::request_response::Subsystem::Keymap(keymap::Response {
                response_type: Some(r),
            }) => Ok(r),
            other => Err(unexpected("keymap", &other)),
        }
    }

    fn behaviors(
        &mut self,
        r: behaviors::request::RequestType,
    ) -> Result<behaviors::response::ResponseType, Error> {
        let req = behaviors::Request {
            request_type: Some(r),
        };
        match self.call(studio::request::Subsystem::Behaviors(req))? {
            studio::request_response::Subsystem::Behaviors(behaviors::Response {
                response_type: Some(r),
            }) => Ok(r),
            other => Err(unexpected("behaviors", &other)),
        }
    }

    pub fn get_device_info(&mut self) -> Result<core::GetDeviceInfoResponse, Error> {
        match self.core(core::request::RequestType::GetDeviceInfo(true))? {
            core::response::ResponseType::GetDeviceInfo(r) => Ok(r),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn get_lock_state(&mut self) -> Result<LockState, Error> {
        match self.core(core::request::RequestType::GetLockState(true))? {
            core::response::ResponseType::GetLockState(s) => match core::LockState::try_from(s) {
                Ok(core::LockState::ZmkStudioCoreLockStateLocked) => Ok(LockState::Locked),
                Ok(core::LockState::ZmkStudioCoreLockStateUnlocked) => Ok(LockState::Unlocked),
                Err(_) => Err(Error::UnexpectedResponse(format!("lock state {s}"))),
            },
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn get_keymap(&mut self) -> Result<keymap::Keymap, Error> {
        match self.keymap(keymap::request::RequestType::GetKeymap(true))? {
            keymap::response::ResponseType::GetKeymap(k) => Ok(k),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn get_physical_layouts(&mut self) -> Result<keymap::PhysicalLayouts, Error> {
        match self.keymap(keymap::request::RequestType::GetPhysicalLayouts(true))? {
            keymap::response::ResponseType::GetPhysicalLayouts(k) => Ok(k),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn list_all_behaviors(&mut self) -> Result<Vec<u32>, Error> {
        match self.behaviors(behaviors::request::RequestType::ListAllBehaviors(true))? {
            behaviors::response::ResponseType::ListAllBehaviors(r) => Ok(r.behaviors),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn get_behavior_details(
        &mut self,
        id: u32,
    ) -> Result<behaviors::GetBehaviorDetailsResponse, Error> {
        let r = behaviors::request::RequestType::GetBehaviorDetails(
            behaviors::GetBehaviorDetailsRequest { behavior_id: id },
        );
        match self.behaviors(r)? {
            behaviors::response::ResponseType::GetBehaviorDetails(r) => Ok(r),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn check_unsaved_changes(&mut self) -> Result<bool, Error> {
        match self.keymap(keymap::request::RequestType::CheckUnsavedChanges(true))? {
            keymap::response::ResponseType::CheckUnsavedChanges(b) => Ok(b),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    /// Change one binding in RAM (not persisted until [`Self::save_changes`]).
    /// `key_position` is the index into the layer's `bindings`.
    pub fn set_layer_binding(
        &mut self,
        layer_id: u32,
        key_position: i32,
        behavior_id: i32,
        param1: u32,
        param2: u32,
    ) -> Result<(), Error> {
        let r = keymap::request::RequestType::SetLayerBinding(keymap::SetLayerBindingRequest {
            layer_id,
            key_position,
            binding: Some(keymap::BehaviorBinding {
                behavior_id,
                param1,
                param2,
            }),
        });
        match self.keymap(r)? {
            keymap::response::ResponseType::SetLayerBinding(c) => {
                match keymap::SetLayerBindingResponse::try_from(c) {
                    Ok(keymap::SetLayerBindingResponse::SetLayerBindingRespOk) => Ok(()),
                    Ok(e) => Err(Error::Rejected(format!("{e:?}"))),
                    Err(_) => Err(Error::UnexpectedResponse(format!("set_layer_binding {c}"))),
                }
            }
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn save_changes(&mut self) -> Result<(), Error> {
        match self.keymap(keymap::request::RequestType::SaveChanges(true))? {
            keymap::response::ResponseType::SaveChanges(r) => match r.result {
                Some(keymap::save_changes_response::Result::Ok(_)) => Ok(()),
                Some(keymap::save_changes_response::Result::Err(c)) => {
                    Err(Error::Rejected(format!("save_changes error code {c}")))
                }
                None => Err(Error::UnexpectedResponse("empty save_changes".into())),
            },
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }

    pub fn discard_changes(&mut self) -> Result<(), Error> {
        match self.keymap(keymap::request::RequestType::DiscardChanges(true))? {
            keymap::response::ResponseType::DiscardChanges(_) => Ok(()),
            o => Err(Error::UnexpectedResponse(format!("{o:?}"))),
        }
    }
}

fn map_io(e: std::io::Error) -> Error {
    if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) {
        Error::Timeout
    } else {
        Error::Io(e)
    }
}

fn unexpected(want: &str, got: &studio::request_response::Subsystem) -> Error {
    Error::UnexpectedResponse(format!("expected {want} response, got {got:?}"))
}
