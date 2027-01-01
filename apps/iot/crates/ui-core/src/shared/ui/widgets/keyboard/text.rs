use crate::shared::intent::ime::{self, COMPOSE, Candidates, Script};
use crate::shared::intent::{Cycling, Layer};
use crate::shared::ui::foundation::selection::{Selection, Side};
use crate::shared::ui::widgets::candidates::{CELL as STRIP_CELL, VIEWPORT as STRIP_VIEWPORT};

/// The longest run a field on this panel holds.
pub const FIELD_BYTES: usize = 24;

/// What the field's one band shows: the keys, the candidate strip, or the selection actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Typing,
    Composing,
    Selecting,
}

/// A text field's contents and the state the keys type with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text<const N: usize> {
    pub(crate) octets: [u8; N],
    pub(crate) len: u8,
    pub(crate) cursor: u8,
    pub(crate) shift: Shift,
    pub(crate) layer: Layer,
    pub(crate) pending: Option<Pending>,
    pub(crate) shift_at: Option<u32>,
    pub(crate) compose: [u8; COMPOSE],
    pub(crate) compose_len: u8,
    pub(crate) ime: bool,
    pub(crate) script: Script,
    /// The strip's absolute travel in pixels, and the offset its finger started from.
    pub(crate) strip: i32,
    pub(crate) strip_base: i32,
    pub(crate) strip_drag: bool,
    pub(crate) strip_viewport: i32,
    pub(crate) sel: Option<Selection>,
    pub(crate) grab: Option<Side>,
    /// A collapsed selection that keeps the bar up: a hold with no word under it, not a caret
    /// placed by a tap.
    pub(crate) caret_bar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Shift {
    #[default]
    Off,
    OneShot,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pending {
    pub(crate) face: u8,
    pub(crate) index: u8,
    pub(crate) shifted: bool,
    pub(crate) at_ms: u32,
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Self {
            octets: [0; N],
            len: 0,
            cursor: 0,
            shift: Shift::Off,
            layer: Layer::Abc,
            pending: None,
            shift_at: None,
            compose: [0; COMPOSE],
            compose_len: 0,
            ime: false,
            script: Script::Simplified,
            strip: 0,
            strip_base: 0,
            strip_drag: false,
            strip_viewport: STRIP_VIEWPORT as i32,
            sel: None,
            grab: None,
            caret_bar: false,
        }
    }

    pub(super) fn push(&mut self, byte: u8) -> bool {
        if self.sel.is_some() {
            self.delete_selection();
        }
        self.insert_at(usize::from(self.cursor), &[byte])
    }

    pub(super) fn insert_at(&mut self, at: usize, bytes: &[u8]) -> bool {
        let len = self.len();
        let at = at.min(len);
        if len + bytes.len() > N {
            return false;
        }
        self.octets.copy_within(at..len, at + bytes.len());
        self.octets[at..at + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len() as u8;
        self.cursor = (at + bytes.len()) as u8;
        true
    }

    pub(super) fn remove(&mut self, start: usize, end: usize) {
        let len = self.len();
        let (start, end) = (start.min(len), end.min(len));
        if start >= end {
            return;
        }
        self.octets.copy_within(end..len, start);
        self.len -= (end - start) as u8;
        self.cursor = start as u8;
    }

    pub(super) fn pop_char(&mut self) {
        let at = usize::from(self.cursor);
        if at == 0 {
            return;
        }
        let mut start = at - 1;
        while start > 0 && self.octets[start] & 0xC0 == 0x80 {
            start -= 1;
        }
        self.remove(start, at);
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.octets[..usize::from(self.len)]
    }

    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.cursor = 0;
        self.compose_len = 0;
        self.reset_strip();
        self.sel = None;
        self.grab = None;
        self.caret_bar = false;
        self.end();
    }

    /// Replaces the whole draft with `bytes`, cut to what fits, caret at the end.
    pub fn set(&mut self, bytes: &[u8]) {
        self.clear();
        let take = bytes.len().min(N);
        self.octets[..take].copy_from_slice(&bytes[..take]);
        self.len = take as u8;
        self.cursor = take as u8;
    }

    /// Where the caret sits, as a byte offset into [`Self::as_bytes`].
    pub fn cursor(&self) -> usize {
        usize::from(self.cursor)
    }

    /// Whether letters type upper case.
    pub fn shift(&self) -> bool {
        self.shift != Shift::Off
    }

    pub fn layer(&self) -> Layer {
        self.layer
    }

    /// Opens the keyboard on `layer`, for a field whose keys are all digits.
    pub fn set_layer(&mut self, layer: Layer) {
        self.layer = layer;
        self.pending = None;
        self.reset_strip();
    }

    pub fn ime(&self) -> bool {
        self.ime
    }

    pub fn script(&self) -> Script {
        self.script
    }

    /// The letter face an IME key shows: the off state, or which rail is on.
    pub fn script_face(&self) -> &'static [u8] {
        if !self.ime {
            b"EN"
        } else {
            match self.script {
                Script::Simplified => "中".as_bytes(),
                Script::Traditional => "繁".as_bytes(),
            }
        }
    }

    pub fn composing(&self) -> bool {
        self.ime && self.compose_len > 0
    }

    pub fn compose(&self) -> &[u8] {
        &self.compose[..usize::from(self.compose_len)]
    }

    /// The first candidate cell the strip shows. The offset is always a whole cell at rest.
    pub fn strip_start(&self) -> u16 {
        u16::try_from(self.strip.max(0) / i32::from(STRIP_CELL)).unwrap_or(u16::MAX)
    }

    /// The sub-cell remainder the painter shifts the window by.
    pub fn strip_shift(&self) -> i16 {
        (self.strip.max(0) % i32::from(STRIP_CELL)) as i16
    }

    pub fn selection(&self) -> Option<Selection> {
        self.sel
    }

    pub fn grab(&self) -> Option<Side> {
        self.grab
    }

    pub fn mode(&self) -> Mode {
        if self
            .sel
            .is_some_and(|sel| !sel.is_empty() || self.caret_bar)
        {
            Mode::Selecting
        } else if self.composing() {
            Mode::Composing
        } else {
            Mode::Typing
        }
    }

    /// The key a repeat tap would cycle, and which of its characters is on the panel.
    pub fn cycling(&self) -> Option<Cycling> {
        let pending = self.pending?;
        Some(Cycling {
            face: pending.face,
            candidates: self.layer.candidates_of(pending.face),
            index: pending.index,
        })
    }

    /// The strip's visible window of candidates.
    pub fn candidates(&self) -> Candidates {
        ime::lookup(self.compose(), self.script, self.strip_start())
    }

    pub(super) fn strip_max(&self) -> i32 {
        let count = i32::from(ime::lookup(self.compose(), self.script, 0).count);
        (count * i32::from(STRIP_CELL) - self.strip_viewport).max(0)
    }

    /// The visible rail width comes from the strip's laid-out box, not the panel default.
    pub fn set_strip_viewport(&mut self, width: i32) {
        self.strip_viewport = width.max(0);
        self.strip = self.strip.clamp(0, self.strip_max());
    }

    pub(super) fn reset_strip(&mut self) {
        self.strip = 0;
        self.strip_base = 0;
        self.strip_drag = false;
    }

    /// Follows the finger; `dx` is travel from where it landed, negative when it moved left.
    pub fn slide(&mut self, dx: i16) {
        if !self.strip_drag {
            self.strip_base = self.strip;
            self.strip_drag = true;
        }
        let raw = self.strip_base - i32::from(dx);
        self.strip = raw.clamp(0, self.strip_max());
    }

    /// The lift snaps to the nearest cell, or to the far edge when the finger went all the way.
    pub fn slide_end(&mut self, dx: i16) {
        let base = if self.strip_drag {
            self.strip_base
        } else {
            self.strip
        };
        let max = self.strip_max();
        let raw = (base - i32::from(dx)).clamp(0, max);
        let cell = i32::from(STRIP_CELL);
        let snapped = if raw >= max - cell / 2 {
            max
        } else {
            ((raw + cell / 2) / cell) * cell
        };
        self.strip = snapped.clamp(0, max);
        self.strip_drag = false;
    }

    pub fn end_compose(&mut self) {
        self.compose_len = 0;
        self.reset_strip();
    }
}
