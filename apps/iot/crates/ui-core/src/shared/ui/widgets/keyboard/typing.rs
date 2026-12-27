use crate::shared::intent::ime::{self, COMPOSE};
use crate::shared::intent::{Key, Layer, MULTITAP_WINDOW_MS};

use super::text::{Pending, Shift, Text};

impl<const N: usize> Text<N> {
    /// Type one key.
    pub fn edit(&mut self, key: Key, at_ms: u32) {
        match key {
            Key::Char(face) if self.letter(face) => self.compose_tap(face, at_ms),
            Key::Char(face) if self.composing() && (face == b' ' || face == b'0') => {
                self.commit(0);
            }
            Key::Char(face) => self.tap(face, at_ms),
            Key::Backspace => {
                self.end();
                if self.compose_len > 0 {
                    self.compose_len -= 1;
                    self.reset_strip();
                } else if self.sel.is_some_and(|sel| !sel.is_empty()) {
                    self.delete_selection();
                } else {
                    self.deselect();
                    self.pop_char();
                }
            }
            Key::Layer => {
                self.end();
                self.layer = self.layer.next();
            }
            Key::Shift => self.shift_tap(at_ms),
            Key::Ime => {
                self.ime = !self.ime;
                self.compose_len = 0;
                self.reset_strip();
                self.sel = None;
                self.grab = None;
                self.caret_bar = false;
                self.end();
            }
            Key::Script => self.script_tap(),
            Key::Candidate(index) => self.commit(index),
            Key::Connect | Key::Cancel | Key::Reveal => self.end(),
        }
    }

    fn letter(&self, face: u8) -> bool {
        let candidates = self.layer.candidates_of(face);
        self.ime
            && self.layer == Layer::Abc
            && !candidates.is_empty()
            && candidates.iter().all(|byte| byte.is_ascii_alphabetic())
    }

    fn tap(&mut self, face: u8, at_ms: u32) {
        let candidates = self.layer.candidates_of(face);
        if candidates.is_empty() {
            // A key that prints a character rather than a phone-layer digit types itself.
            self.end();
            self.push(face);
            return;
        }
        let cycling = candidates.len() > 1
            && self.pending.is_some_and(|pending| {
                pending.face == face && at_ms.saturating_sub(pending.at_ms) <= MULTITAP_WINDOW_MS
            });
        let index = match (cycling, self.pending) {
            (true, Some(pending)) => (pending.index + 1) % candidates.len() as u8,
            _ => 0,
        };
        if cycling {
            // The previous tap put its letter at the caret, which may sit mid-value.
            self.pop_char();
        }
        let shifted = match (cycling, self.pending) {
            (true, Some(pending)) => pending.shifted,
            _ => self.spend_shift(candidates[usize::from(index)]),
        };
        let candidate = candidates[usize::from(index)];
        let byte = if shifted {
            candidate.to_ascii_uppercase()
        } else {
            candidate
        };
        if self.push(byte) {
            self.pending = Some(Pending {
                face,
                index,
                shifted,
                at_ms,
            });
        } else {
            self.pending = None;
        }
    }

    fn compose_tap(&mut self, face: u8, at_ms: u32) {
        let candidates = self.layer.candidates_of(face);
        let cycling = self.pending.is_some_and(|pending| {
            pending.face == face && at_ms.saturating_sub(pending.at_ms) <= MULTITAP_WINDOW_MS
        });
        let index = match (cycling, self.pending) {
            (true, Some(pending)) => (pending.index + 1) % candidates.len() as u8,
            _ => 0,
        };
        if cycling {
            self.compose_len = self.compose_len.saturating_sub(1);
        }
        if self.compose_len < COMPOSE as u8 {
            self.compose[usize::from(self.compose_len)] = candidates[usize::from(index)];
            self.compose_len += 1;
            self.reset_strip();
            self.pending = Some(Pending {
                face,
                index,
                shifted: false,
                at_ms,
            });
        } else {
            self.pending = None;
        }
    }

    fn shift_tap(&mut self, at_ms: u32) {
        self.end();
        let repeated = self
            .shift_at
            .is_some_and(|at| at_ms.saturating_sub(at) <= MULTITAP_WINDOW_MS);
        self.shift = match (self.shift, repeated) {
            (Shift::Locked, _) => Shift::Off,
            (Shift::OneShot, true) => Shift::Locked,
            _ => Shift::OneShot,
        };
        self.shift_at = Some(at_ms);
    }

    pub(super) fn end(&mut self) {
        self.pending = None;
    }

    fn spend_shift(&mut self, candidate: u8) -> bool {
        let letter = candidate.to_ascii_uppercase() != candidate;
        match self.shift {
            Shift::Off => false,
            Shift::OneShot if letter => {
                self.shift = Shift::Off;
                true
            }
            Shift::OneShot | Shift::Locked => letter,
        }
    }

    /// The script key: only acts while Chinese is on, and converts the whole field one
    /// character at a time so cursor and selection offsets keep pointing at the same bytes.
    fn script_tap(&mut self) {
        if !self.ime {
            return;
        }
        self.end();
        let script = self.script.toggled();
        self.script = script;
        let len = self.len();
        ime::convert(&mut self.octets[..len], script);
        self.reset_strip();
    }

    /// Commits the absolute candidate `index`, keeping the pinyin if the field has no room.
    pub fn commit(&mut self, index: u16) {
        let found = self.candidates();
        if index < found.start || index >= found.count {
            return;
        }
        let slot = usize::from(index - found.start);
        let Some(&code) = found.chars.get(slot) else {
            return;
        };
        let Some(ch) = char::from_u32(code) else {
            return;
        };
        let mut buf = [0u8; 4];
        let bytes = ch.encode_utf8(&mut buf);
        if self.insert_at(usize::from(self.cursor), bytes.as_bytes()) {
            self.compose_len = 0;
            self.reset_strip();
            self.end();
        }
    }
}
