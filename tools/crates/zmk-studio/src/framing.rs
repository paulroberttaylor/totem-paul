//! Byte framing for the ZMK Studio RPC stream.
//!
//! Mirrors `zmkfirmware/zmk-studio-ts-client` `src/framing.ts` and the firmware's
//! `app/src/studio/msg_framing.c` (v0.3.0):
//!
//! * a frame is `SOF payload... EOF`
//! * any payload byte equal to SOF, ESC or EOF is preceded by an ESC byte (the byte itself is
//!   sent unchanged after the ESC; there is no XOR/transform)
//! * `SOF = 0xAB`, `ESC = 0xAC`, `EOF = 0xAD`

use crate::Error;

pub const SOF: u8 = 0xAB;
pub const ESC: u8 = 0xAC;
pub const EOF: u8 = 0xAD;

/// Wrap `payload` in a frame.
pub fn encode(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.push(SOF);
    for &b in payload {
        if matches!(b, SOF | ESC | EOF) {
            out.push(ESC);
        }
        out.push(b);
    }
    out.push(EOF);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    AwaitingData,
    Escaped,
}

/// Incremental frame decoder. Feed it bytes as they arrive.
#[derive(Debug)]
pub struct Decoder {
    state: State,
    data: Vec<u8>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            data: Vec::new(),
        }
    }

    /// Feed one byte. Returns `Ok(Some(payload))` when a frame completes.
    ///
    /// Unlike the TypeScript client (which errors on a non-SOF byte while idle), stray bytes
    /// between frames are skipped, so a stale partial frame from an earlier session cannot wedge
    /// the connection. An SOF in the middle of a frame is still an error (as in the TS client).
    pub fn push(&mut self, b: u8) -> Result<Option<Vec<u8>>, Error> {
        match self.state {
            State::Idle => {
                if b == SOF {
                    self.state = State::AwaitingData;
                }
            }
            State::AwaitingData => match b {
                SOF => {
                    self.reset();
                    return Err(Error::Framing("unexpected SOF mid-frame".into()));
                }
                ESC => self.state = State::Escaped,
                EOF => {
                    self.state = State::Idle;
                    return Ok(Some(std::mem::take(&mut self.data)));
                }
                _ => self.data.push(b),
            },
            State::Escaped => {
                self.data.push(b);
                self.state = State::AwaitingData;
            }
        }
        Ok(None)
    }

    pub fn reset(&mut self) {
        self.state = State::Idle;
        self.data.clear();
    }
}
