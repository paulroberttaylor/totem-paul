use std::collections::VecDeque;
use std::io::{self, Read, Write};

use prost::Message;
use zmk_studio::framing::{self, Decoder, EOF, ESC, SOF};
use zmk_studio::proto::zmk::{core, keymap, meta, studio};
use zmk_studio::{Client, Error, LockState, keycode_to_usage, usage_to_keycode};

fn decode_all(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut d = Decoder::new();
    bytes.iter().filter_map(|b| d.push(*b).unwrap()).collect()
}

#[test]
fn framing_round_trip_with_escapes() {
    let payload = vec![0x00, SOF, 0x10, ESC, EOF, 0xFF, SOF, SOF];
    let enc = framing::encode(&payload);
    assert_eq!(enc[0], SOF);
    assert_eq!(*enc.last().unwrap(), EOF);
    assert_eq!(enc.len(), payload.len() + 2 + 5);
    assert_eq!(&enc[1..4], &[0x00, ESC, SOF]);
    assert_eq!(decode_all(&enc), vec![payload]);
}

#[test]
fn framing_two_frames_and_empty_and_junk() {
    let mut s = vec![0x42];
    s.extend(framing::encode(&[]));
    s.extend(framing::encode(&[1, 2, 3]));
    assert_eq!(decode_all(&s), vec![vec![], vec![1, 2, 3]]);
}

#[test]
fn framing_sof_mid_frame_is_error() {
    let mut d = Decoder::new();
    d.push(SOF).unwrap();
    assert!(matches!(d.push(SOF), Err(Error::Framing(_))));
}

/// In-memory device: decodes framed requests written to it and queues framed responses.
struct Fake {
    dec: Decoder,
    out: VecDeque<u8>,
    locked: bool,
    notify_first: bool,
}

impl Fake {
    fn new(locked: bool) -> Self {
        Fake {
            dec: Decoder::new(),
            out: VecDeque::new(),
            locked,
            notify_first: false,
        }
    }
    fn reply(&mut self, id: u32, s: studio::request_response::Subsystem) {
        let r = studio::Response {
            r#type: Some(studio::response::Type::RequestResponse(
                studio::RequestResponse {
                    request_id: id,
                    subsystem: Some(s),
                },
            )),
        };
        self.out.extend(framing::encode(&r.encode_to_vec()));
    }
    fn handle(&mut self, req: studio::Request) {
        use studio::request::Subsystem as Q;
        use studio::request_response::Subsystem as R;
        if self.notify_first {
            let n = studio::Response {
                r#type: Some(studio::response::Type::Notification(studio::Notification {
                    subsystem: Some(studio::notification::Subsystem::Keymap(
                        keymap::Notification {
                            notification_type: Some(
                                keymap::notification::NotificationType::UnsavedChangesStatusChanged(
                                    true,
                                ),
                            ),
                        },
                    )),
                })),
            };
            self.out.extend(framing::encode(&n.encode_to_vec()));
        }
        let id = req.request_id;
        match req.subsystem.unwrap() {
            Q::Core(c) => match c.request_type.unwrap() {
                core::request::RequestType::GetDeviceInfo(_) => self.reply(
                    id,
                    R::Core(core::Response {
                        response_type: Some(core::response::ResponseType::GetDeviceInfo(
                            core::GetDeviceInfoResponse {
                                name: "Totem".into(),
                                // contains framing bytes to exercise escaping end to end
                                serial_number: vec![SOF, ESC, EOF, 1],
                            },
                        )),
                    }),
                ),
                core::request::RequestType::GetLockState(_) => {
                    let st = if self.locked {
                        core::LockState::ZmkStudioCoreLockStateLocked
                    } else {
                        core::LockState::ZmkStudioCoreLockStateUnlocked
                    };
                    self.reply(
                        id,
                        R::Core(core::Response {
                            response_type: Some(core::response::ResponseType::GetLockState(
                                st as i32,
                            )),
                        }),
                    )
                }
                _ => unreachable!(),
            },
            Q::Keymap(k) => {
                if self.locked {
                    return self.reply(
                        id,
                        R::Meta(meta::Response {
                            response_type: Some(meta::response::ResponseType::SimpleError(
                                meta::ErrorConditions::UnlockRequired as i32,
                            )),
                        }),
                    );
                }
                assert!(matches!(
                    k.request_type,
                    Some(keymap::request::RequestType::GetKeymap(true))
                ));
                self.reply(
                    id,
                    R::Keymap(keymap::Response {
                        response_type: Some(keymap::response::ResponseType::GetKeymap(
                            keymap::Keymap {
                                layers: vec![keymap::Layer {
                                    id: 0,
                                    name: "Base".into(),
                                    bindings: vec![keymap::BehaviorBinding {
                                        behavior_id: 3,
                                        param1: 0x0007_0004,
                                        param2: 0,
                                    }],
                                }],
                                available_layers: 2,
                                max_layer_name_length: 20,
                            },
                        )),
                    }),
                )
            }
            Q::Behaviors(_) => unreachable!(),
        }
    }
}

impl Write for Fake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for b in buf {
            if let Some(frame) = self.dec.push(*b).unwrap() {
                let req = studio::Request::decode(frame.as_slice()).unwrap();
                self.handle(req);
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Fake {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.out.pop_front() {
            Some(b) => {
                buf[0] = b;
                Ok(1)
            }
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "no data")),
        }
    }
}

#[test]
fn info_lock_and_keymap() {
    let mut f = Fake::new(false);
    f.notify_first = true;
    let mut c = Client::new(f);
    let info = c.get_device_info().unwrap();
    assert_eq!(info.name, "Totem");
    assert_eq!(info.serial_number, vec![SOF, ESC, EOF, 1]);
    assert_eq!(c.get_lock_state().unwrap(), LockState::Unlocked);
    let km = c.get_keymap().unwrap();
    assert_eq!(km.layers[0].name, "Base");
    assert_eq!(
        usage_to_keycode(km.layers[0].bindings[0].param1).as_deref(),
        Some("A")
    );
    assert_eq!(c.take_notifications().len(), 3);
}

#[test]
fn locked_keymap_is_rejected() {
    let mut c = Client::new(Fake::new(true));
    assert_eq!(c.get_lock_state().unwrap(), LockState::Locked);
    assert!(matches!(c.get_keymap(), Err(Error::Locked)));
}

#[test]
fn silent_device_times_out() {
    struct Silent;
    impl Read for Silent {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::TimedOut.into())
        }
    }
    impl Write for Silent {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    assert!(matches!(
        Client::new(Silent).get_device_info(),
        Err(Error::Timeout)
    ));
}

#[test]
fn keycode_round_trips() {
    for n in [
        "A",
        "N1",
        "SEMI",
        "COMMA",
        "DOT",
        "FSLH",
        "SQT",
        "GRAVE",
        "LBKT",
        "RBKT",
        "BSLH",
        "MINUS",
        "EQUAL",
        "SPACE",
        "RET",
        "ESC",
        "BSPC",
        "DEL",
        "TAB",
        "LEFT",
        "RIGHT",
        "UP",
        "DOWN",
        "HOME",
        "END",
        "PG_UP",
        "PG_DN",
        "LSHFT",
        "LCTRL",
        "LALT",
        "LGUI",
        "RSHFT",
        "RCTRL",
        "RALT",
        "RGUI",
        "F1",
        "F24",
        "EXCL",
        "AT",
        "HASH",
        "DLLR",
        "PRCNT",
        "CARET",
        "AMPS",
        "ASTRK",
        "LPAR",
        "RPAR",
        "UNDER",
        "PLUS",
        "TILDE",
        "PIPE",
        "COLON",
        "DQT",
        "LT",
        "GT",
        "QMARK",
        "LBRC",
        "RBRC",
        "LC(B)",
        "LA(N3)",
        "LC(LS(TAB))",
    ] {
        let u = keycode_to_usage(n).unwrap_or_else(|| panic!("no usage for {n}"));
        assert_eq!(usage_to_keycode(u).as_deref(), Some(n), "{n} -> {u:#x}");
    }
    assert_eq!(keycode_to_usage("A"), Some(0x0007_0004));
    assert_eq!(keycode_to_usage("LC(B)"), Some(0x0107_0005));
    assert_eq!(keycode_to_usage("LA(N3)"), Some(0x0407_0020));
    assert_eq!(usage_to_keycode(0x0107_0005).as_deref(), Some("LC(B)"));
    // legacy page-less usage and unknown
    assert_eq!(usage_to_keycode(0x04).as_deref(), Some("A"));
    assert_eq!(usage_to_keycode(0x0007_FFFF), None);
    assert_eq!(keycode_to_usage("NOPE"), None);
}
