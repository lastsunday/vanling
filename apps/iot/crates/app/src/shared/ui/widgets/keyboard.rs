//! The panel's keyboard: the text a field holds, the key grid it is typed on, the multi-tap
//! that fits a whole alphabet into ten keys, and the pinyin composition the same keys feed.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::GLYPH;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::ime::{self, COMPOSE, Candidates, Script};
use crate::shared::intent::{Cycling, GestureIntent, Key, Layer, MULTITAP_WINDOW_MS};
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::selection::{Selection, Side, word_at};
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::{FIELD_PAD, Theme};
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::interaction::input::{at_ms, tap};

use super::candidates::{CELL as STRIP_CELL, TAG as STRIP_TAG, VIEWPORT as STRIP_VIEWPORT};
use super::paint;

/// The longest run a field on this panel holds.
pub const FIELD_BYTES: usize = 24;

/// How near a selection's end a press grabs it.
const GRAB: i32 = 12;

/// Keys across and down; the grid's shape is also its hit test.
pub const COLUMNS: usize = 4;
pub const ROWS: usize = 4;
pub const KEYS: usize = COLUMNS * ROWS;

/// One key's height: four rows plus a field fit the page body.
pub const KEY_H: i32 = iot_core::ui::panel::TOUCH_MIN as i32;
pub const H: i16 = (KEY_H * ROWS as i32) as i16;

/// The keyboard's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Keyboard as u16;

/// The grid as a widget: it owns its slot, height, layer and painter. The page only hands it
/// the text and the column width.
pub struct Keyboard<const N: usize> {
    text: Text<N>,
    width: i16,
    z: u8,
    docked: bool,
}

impl<const N: usize> Keyboard<N> {
    pub const fn new(text: Text<N>) -> Self {
        Self {
            text,
            width: 0,
            z: 0,
            docked: false,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn z(mut self, z: u8) -> Self {
        self.z = z;
        self
    }

    /// Pins the grid to the bottom of its parent instead of leaving it in the flow.
    pub const fn docked(mut self) -> Self {
        self.docked = true;
        self
    }
}

impl<const N: usize> Widget for Keyboard<N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new()
            .height(H)
            .tag(TAG)
            .interact(role::KEYBOARD, self.text.layer().code(), 0)
            .z_index(self.z);
        if self.docked {
            style = style.absolute().left(0).bottom(0);
        }
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            draw(canvas, rect, self.text, theme);
        })
    }
}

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
    octets: [u8; N],
    len: u8,
    cursor: u8,
    shift: Shift,
    layer: Layer,
    pending: Option<Pending>,
    shift_at: Option<u32>,
    compose: [u8; COMPOSE],
    compose_len: u8,
    ime: bool,
    script: Script,
    /// The strip's absolute travel in pixels, and the offset its finger started from.
    strip: i32,
    strip_base: i32,
    strip_drag: bool,
    sel: Option<Selection>,
    grab: Option<Side>,
    /// A collapsed selection that keeps the bar up: a hold with no word under it, not a caret
    /// placed by a tap.
    caret_bar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Shift {
    #[default]
    Off,
    OneShot,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    face: u8,
    index: u8,
    shifted: bool,
    at_ms: u32,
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
            sel: None,
            grab: None,
            caret_bar: false,
        }
    }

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

    fn end(&mut self) {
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

    fn push(&mut self, byte: u8) -> bool {
        if self.sel.is_some() {
            self.delete_selection();
        }
        self.insert_at(usize::from(self.cursor), &[byte])
    }

    fn insert_at(&mut self, at: usize, bytes: &[u8]) -> bool {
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

    fn remove(&mut self, start: usize, end: usize) {
        let len = self.len();
        let (start, end) = (start.min(len), end.min(len));
        if start >= end {
            return;
        }
        self.octets.copy_within(end..len, start);
        self.len -= (end - start) as u8;
        self.cursor = start as u8;
    }

    fn pop_char(&mut self) {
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

    fn strip_max(&self) -> i32 {
        let count = i32::from(ime::lookup(self.compose(), self.script, 0).count);
        (count * i32::from(STRIP_CELL) - i32::from(STRIP_VIEWPORT)).max(0)
    }

    fn reset_strip(&mut self) {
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

    pub fn select_all(&mut self) {
        if self.len == 0 {
            return;
        }
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection {
            anchor: 0,
            focus: self.len as u16,
        });
        self.cursor = self.len;
        self.grab = None;
        self.caret_bar = false;
    }

    pub fn deselect(&mut self) {
        self.sel = None;
        self.grab = None;
        self.caret_bar = false;
    }

    pub fn end_compose(&mut self) {
        self.compose_len = 0;
        self.reset_strip();
    }

    pub fn selected(&self) -> Option<&[u8]> {
        let (start, end) = self.sel?.range();
        if start >= end {
            return None;
        }
        let len = self.len();
        Some(&self.octets[start.min(len)..end.min(len)])
    }

    /// A press on the value: within reach of a run's end it grabs that end, otherwise it
    /// places the caret at `x`. A tap's caret keeps the keyboard; collapsing a run keeps the
    /// bar until the lift.
    pub fn press_at(&mut self, x: i32, rect: Rect) {
        let at = self.offset_at(x, rect);
        let Some(sel) = self.sel else {
            self.place_caret(at, false);
            return;
        };
        let (start, end) = sel.range();
        let left = self.x_at(start, rect);
        let right = self.x_at(end, rect);
        let (dl, dr) = ((x - left).abs(), (x - right).abs());
        if start < end && dl.min(dr) <= GRAB {
            self.grab = Some(if dl <= dr { Side::Left } else { Side::Right });
        } else {
            self.place_caret(at, start < end || self.caret_bar);
        }
    }

    /// Moves the grabbed end, or extends the selection from the press point.
    pub fn drag_to(&mut self, x: i32, rect: Rect) {
        let Some(mut sel) = self.sel else {
            return;
        };
        let at = self.offset_at(x, rect);
        match self.grab {
            Some(Side::Left) => sel.anchor = at,
            Some(Side::Right) => sel.focus = at,
            None => sel.focus = at,
        }
        self.sel = Some(sel);
        self.cursor = at as u8;
        self.caret_bar = false;
    }

    /// Selects the word under `x`: one hanzi, a run of ASCII word characters, or one symbol.
    /// `false` when the point holds no word, so the caller can place a caret instead.
    pub fn select_word(&mut self, x: i32, rect: Rect) -> bool {
        let at = self.offset_at(x, rect);
        let (start, end) = word_at(self.as_bytes(), usize::from(at));
        if start == end {
            return false;
        }
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection::new(start, end));
        self.cursor = end as u8;
        self.grab = None;
        self.caret_bar = false;
        true
    }

    /// Collapses the selection to the point `x` lands on, so the bar still offers Paste on an
    /// empty or wordless field.
    pub fn caret_at(&mut self, x: i32, rect: Rect) {
        self.place_caret(self.offset_at(x, rect), true);
    }

    fn place_caret(&mut self, at: u16, bar: bool) {
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection::new(at, at));
        self.cursor = at as u8;
        self.grab = None;
        self.caret_bar = bar;
    }

    /// The lift of a selection press: a grabbed end is let go, a collapsed tap drops the
    /// selection, and a drag's run stays.
    pub fn lift_selection(&mut self) {
        if self.grab.is_some() {
            self.grab = None;
        } else if self.sel.is_some_and(Selection::is_empty) {
            self.sel = None;
            self.caret_bar = false;
        }
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some(sel) = self.sel else {
            return false;
        };
        let (start, end) = sel.range();
        self.remove(start, end);
        self.sel = None;
        self.grab = None;
        self.caret_bar = false;
        true
    }

    /// How many of `bytes` fit when they replace the selection, or go in at the cursor, ending
    /// on a character boundary. A clipboard longer than the field is cut, not refused: a copied
    /// paragraph still gives its head to a short field.
    pub fn fitting(&self, bytes: &[u8]) -> usize {
        let freed = self.selected().map_or(0, <[u8]>::len);
        let free = N.saturating_sub(self.len() - freed);
        let mut take = 0;
        for (at, ch) in core::str::from_utf8(bytes).unwrap_or("").char_indices() {
            if at + ch.len_utf8() > free {
                break;
            }
            take = at + ch.len_utf8();
        }
        take
    }

    /// Whether any of `bytes` fits when it replaces the selection, or goes in at the cursor.
    pub fn room_for(&self, bytes: &[u8]) -> bool {
        self.fitting(bytes) > 0
    }

    /// Replaces the selection, or inserts at the cursor, with the longest prefix that fits. An
    /// empty value or one whose first character does not fit is a no-op.
    pub fn paste(&mut self, bytes: &[u8]) -> bool {
        let take = self.fitting(bytes);
        if take == 0 {
            return false;
        }
        let (start, end) = self
            .sel
            .map(Selection::range)
            .unwrap_or((usize::from(self.cursor), usize::from(self.cursor)));
        self.remove(start, end);
        self.sel = None;
        self.caret_bar = false;
        self.insert_at(start, &bytes[..take])
    }

    fn offset_at(&self, x: i32, rect: Rect) -> u16 {
        let mut pen = rect.x + i32::from(FIELD_PAD);
        if x <= pen {
            return 0;
        }
        let face = iot_core::ui::font::Face::new();
        let mut at = 0usize;
        for ch in core::str::from_utf8(self.as_bytes()).unwrap_or("").chars() {
            let advance = face.advance(ch) as i32;
            if x < pen + advance / 2 {
                break;
            }
            pen += advance;
            at += ch.len_utf8();
        }
        at as u16
    }

    /// The panel x a byte offset sits at, for placing and grabbing a selection's ends.
    fn x_at(&self, offset: usize, rect: Rect) -> i32 {
        let bytes = self.as_bytes();
        let offset = offset.min(bytes.len());
        let mut pen = rect.x + i32::from(FIELD_PAD);
        let face = iot_core::ui::font::Face::new();
        for ch in core::str::from_utf8(&bytes[..offset]).unwrap_or("").chars() {
            pen += face.advance(ch) as i32;
        }
        pen
    }
}

/// A text field and the keyboard's focus: the draft it holds and whether the keys own the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field<const N: usize> {
    tag: u16,
    focused: bool,
    text: Text<N>,
    /// Where the value starts inside the box, for a field that draws a mark before it.
    lead: i16,
}

impl<const N: usize> Default for Field<N> {
    fn default() -> Self {
        Self::new(0)
    }
}

impl<const N: usize> Field<N> {
    /// `tag` is the box the field draws itself as; gestures on any other box are ignored.
    pub const fn new(tag: u16) -> Self {
        Self {
            tag,
            focused: false,
            text: Text::new(),
            lead: 0,
        }
    }

    /// How far the value sits from the box's left edge; presses read against the value.
    pub const fn lead(mut self, lead: i16) -> Self {
        self.lead = lead;
        self
    }

    pub const fn focused(&self) -> bool {
        self.focused
    }

    /// Replaces the draft wholesale, for a field a dropdown fills.
    pub fn set(&mut self, bytes: &[u8]) {
        self.text.set(bytes);
    }

    pub const fn text(&self) -> Text<N> {
        self.text
    }

    pub fn text_mut(&mut self) -> &mut Text<N> {
        &mut self.text
    }

    pub fn mode(&self) -> Mode {
        self.text.mode()
    }

    pub fn toggle(&mut self) {
        self.focused = !self.focused;
    }

    pub fn blur(&mut self) {
        self.focused = false;
    }

    /// A key while the field owns the panel: `Cancel` steps back one level, every other key
    /// edits the draft.
    pub fn key(&mut self, key: Key, at_ms: u32) {
        if key != Key::Cancel {
            self.text.edit(key, at_ms);
        } else if self.text.selection().is_some() {
            self.text.deselect();
        } else if self.text.composing() {
            self.text.end_compose();
        } else {
            self.focused = false;
        }
    }

    pub fn select_all(&mut self) {
        self.text.select_all();
    }

    pub fn deselect(&mut self) {
        self.text.deselect();
    }

    pub fn selected(&self) -> Option<&[u8]> {
        self.text.selected()
    }

    pub fn selection(&self) -> Option<Selection> {
        self.text.selection()
    }

    pub fn cut(&mut self) -> bool {
        self.text.delete_selection()
    }

    pub fn paste(&mut self, bytes: &[u8]) -> bool {
        self.text.paste(bytes)
    }

    /// The key a panel point lands on, on the layer the draft has typed to.
    pub fn key_at(&self, rect: Rect, x: i32, y: i32) -> Option<Key> {
        key_at(rect, x, y, self.text.layer())
    }

    /// The box with its left edge at the value's own origin, so a press reads the byte under
    /// the finger rather than the mark the box drew before it.
    fn value_rect(&self, rect: Rect) -> Rect {
        Rect::new(rect.x + i32::from(self.lead), rect.y, rect.w, rect.h)
    }
}

impl<const N: usize> Controller for Field<N> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        match *intent {
            GestureIntent::Key { tag, key, at_ms } if tag == TAG => self.key(key, at_ms),
            // The candidate strip lives outside the field's own box but feeds the same draft.
            GestureIntent::Slide { tag, dx, .. } if tag == STRIP_TAG => self.text.slide(dx),
            GestureIntent::SlideEnd { tag, dx, .. } if tag == STRIP_TAG => {
                self.text.slide_end(dx);
            }
            GestureIntent::Press { tag, x, rect, .. } if tag == self.tag => {
                self.text.press_at(i32::from(x), self.value_rect(rect));
            }
            GestureIntent::Drag { tag, x, rect, .. } if tag == self.tag => {
                self.text.drag_to(i32::from(x), self.value_rect(rect));
            }
            GestureIntent::Hold { tag, x, rect, .. } if tag == self.tag => {
                self.focused = true;
                if self.text.grab().is_some() {
                    // A slow drag of one end: the lift lets the handle go, the run stays.
                    self.text.lift_selection();
                } else if !self.text.select_word(i32::from(x), self.value_rect(rect)) {
                    self.text.caret_at(i32::from(x), self.value_rect(rect));
                }
            }
            GestureIntent::Tap { tag, .. }
                if tag == self.tag && self.text.selection().is_some() =>
            {
                self.text.lift_selection();
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn reset(&mut self) {
        self.blur();
        self.text.deselect();
        self.text.end_compose();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Digit(usize),
    Literal(u8),
    Control(Key),
}

const CELLS: [Cell; KEYS] = [
    Cell::Digit(0),
    Cell::Digit(1),
    Cell::Digit(2),
    Cell::Control(Key::Backspace),
    Cell::Digit(3),
    Cell::Digit(4),
    Cell::Digit(5),
    Cell::Control(Key::Layer),
    Cell::Digit(6),
    Cell::Digit(7),
    Cell::Digit(8),
    Cell::Control(Key::Shift),
    Cell::Literal(b' '),
    Cell::Digit(9),
    Cell::Control(Key::Cancel),
    Cell::Control(Key::Ime),
];

/// The key in the grid's `cell`, if the cell holds one.
pub fn key_of(layer: Layer, cell: usize) -> Option<Key> {
    Some(match *CELLS.get(cell)? {
        Cell::Digit(digit) => Key::Char(layer.face(digit)),
        Cell::Literal(byte) => Key::Char(byte),
        Cell::Control(key) => key,
    })
}

/// The key a tap asks for, on the layer the frame's role carries.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let layer = Layer::from_code(hit.interaction.a);
    match gesture {
        GestureEvent::LongPress { x, y, .. } => {
            let cell = cell_at(hit.rect, i32::from(*x), i32::from(*y))?;
            (key_of(layer, cell) == Some(Key::Ime)).then_some(GestureIntent::Key {
                tag: TAG,
                key: Key::Script,
                at_ms: 0,
            })
        }
        _ => tap(gesture, |x, y| key_at(hit.rect, x, y, layer)).map(|key| GestureIntent::Key {
            tag: TAG,
            key,
            at_ms: at_ms(gesture),
        }),
    }
}

pub fn key_at(rect: Rect, x: i32, y: i32, layer: Layer) -> Option<Key> {
    key_of(layer, cell_at(rect, x, y)?)
}

fn cell_at(rect: Rect, x: i32, y: i32) -> Option<usize> {
    if !rect.contains(x, y) {
        return None;
    }
    let column = usize::try_from((x - rect.x) / key_width(rect)).ok()?;
    let row = usize::try_from((y - rect.y) / KEY_H).ok()?;
    (column < COLUMNS && row < ROWS).then_some(row * COLUMNS + column)
}

fn key_width(rect: Rect) -> i32 {
    (rect.w / COLUMNS as i32).max(1)
}

/// The middle of the grid's `cell`, for a test that has to tap one.
pub fn key_centre(rect: Rect, cell: usize) -> (u16, u16) {
    let column = cell % COLUMNS;
    let row = cell / COLUMNS;
    (
        u16::try_from(rect.x + column as i32 * key_width(rect) + key_width(rect) / 2).unwrap_or(0),
        u16::try_from(rect.y + row as i32 * KEY_H + KEY_H / 2).unwrap_or(0),
    )
}

/// Draws the grid the hit test reads. Every cell is one key.
pub fn draw<const N: usize>(canvas: &mut Canvas<'_>, rect: Rect, text: Text<N>, theme: &Theme) {
    let width = key_width(rect);
    let cycling = text.cycling();
    let ime_face = text.script_face();
    for cell in 0..KEYS {
        let Some(key) = key_of(text.layer(), cell) else {
            continue;
        };
        let key_rect = Rect::new(
            rect.x + (cell % COLUMNS) as i32 * width,
            rect.y + (cell / COLUMNS) as i32 * KEY_H,
            width,
            KEY_H,
        );
        canvas.set_color(Some(theme.muted));
        canvas.stroke_rect(key_rect);

        let mut face_buf = [0u8; 4];
        let face = face_of(key, text.layer(), text.shift(), ime_face, &mut face_buf);
        let top = key_rect.y as usize + 4;
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(face, centre(canvas, face, key_rect), top);

        let mut run_buf = [0u8; 4];
        let run = run_of(key, text.layer(), text.shift(), &mut run_buf);
        if run.is_empty() {
            continue;
        }
        let run_top = top + iot_core::ui::panel::LINE;
        canvas.set_color(Some(theme.muted));
        let left = centre(canvas, run, key_rect);
        canvas.draw_text(run, left, run_top);
        if let Some(cycling) = cycling.filter(|cycling| key == Key::Char(cycling.face)) {
            let index = usize::from(cycling.index);
            canvas.set_color(Some(theme.foreground));
            canvas.draw_text(&run[index..=index], left + index * GLYPH, run_top);
        }
    }
}

fn centre(canvas: &Canvas<'_>, run: &[u8], rect: Rect) -> usize {
    let width = canvas.measure(run) as i32;
    (rect.x + (rect.w - width).max(0) / 2) as usize
}

fn face_of<'a>(
    key: Key,
    layer: Layer,
    shift: bool,
    ime_face: &'a [u8],
    out: &'a mut [u8; 4],
) -> &'a [u8] {
    match key {
        Key::Char(byte) => {
            out[0] = if shift {
                byte.to_ascii_uppercase()
            } else {
                byte
            };
            &out[..1]
        }
        Key::Backspace => b"<",
        Key::Shift => b"^",
        Key::Layer => match layer {
            Layer::Abc => b"12",
            Layer::Digits => b"#",
            Layer::Symbols => b"&",
            Layer::More => b"ab",
        },
        Key::Cancel => b"OK",
        Key::Ime => ime_face,
        Key::Connect | Key::Reveal | Key::Candidate(_) | Key::Script => b"",
    }
}

/// The characters a key cycles, shifted; empty when the key types only one.
fn run_of(key: Key, layer: Layer, shift: bool, out: &mut [u8; 4]) -> &[u8] {
    let Key::Char(byte) = key else {
        return b"";
    };
    let candidates = layer.candidates_of(byte);
    if candidates.len() <= 1 {
        return b"";
    }
    for (slot, candidate) in out.iter_mut().zip(candidates) {
        *slot = if shift {
            candidate.to_ascii_uppercase()
        } else {
            *candidate
        };
    }
    &out[..candidates.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn the_grid_holds_every_character_key_and_the_controls() {
        let keys: Vec<Key> = (0..KEYS)
            .filter_map(|cell| key_of(Layer::Abc, cell))
            .collect();
        assert_eq!(keys.len(), KEYS, "every cell is a key");
        for key in [
            Key::Backspace,
            Key::Shift,
            Key::Layer,
            Key::Cancel,
            Key::Ime,
        ] {
            assert!(keys.contains(&key), "{key:?} is missing");
        }
    }

    #[test]
    fn a_tap_types_and_a_repeat_cycles() {
        let mut text = Text::<FIELD_BYTES>::default();
        let two = Layer::Abc.face(1);
        text.edit(Key::Char(two), 0);
        assert_eq!(text.as_bytes(), b"a");
        text.edit(Key::Char(two), 100);
        assert_eq!(text.as_bytes(), b"b");
        text.edit(Key::Char(two), 200);
        assert_eq!(text.as_bytes(), b"c");
        text.edit(Key::Char(two), 300);
        assert_eq!(text.as_bytes(), b"a");
    }

    #[test]
    fn a_hold_on_a_grabbed_field_end_only_lets_it_go() {
        let rect = Rect::new(20, 10, 200, 44);
        let mut field = Field::<FIELD_BYTES>::new(7).lead(9);
        field.text_mut().paste(b"abc def");
        field.select_all();
        let x = field.text().x_at(7, field.value_rect(rect));
        let x = u16::try_from(x).expect("a panel x");
        field.handle_event(&GestureIntent::Press {
            id: 0,
            tag: 7,
            value: 0,
            x,
            y: 20,
            rect,
        });
        assert_eq!(field.text().grab(), Some(Side::Right));
        field.handle_event(&GestureIntent::Hold {
            id: 0,
            tag: 7,
            x,
            y: 20,
            rect,
        });
        assert_eq!(field.text().grab(), None, "the slow lift let the end go");
        assert_eq!(
            field.selection().map(Selection::range),
            Some((0, 7)),
            "and kept the whole run instead of re-selecting one word"
        );
    }

    #[test]
    fn a_gap_ends_the_cycle_and_backspace_removes_the_last() {
        let mut text = Text::<FIELD_BYTES>::default();
        let two = Layer::Abc.face(1);
        text.edit(Key::Char(two), 0);
        text.edit(Key::Char(two), MULTITAP_WINDOW_MS + 1);
        assert_eq!(text.as_bytes(), b"aa", "a new tap starts the cycle over");
        text.edit(Key::Backspace, 0);
        assert_eq!(text.as_bytes(), b"a");
    }

    #[test]
    fn the_field_stops_at_its_capacity() {
        let mut text = Text::<4>::default();
        for _ in 0..8 {
            text.edit(Key::Char(b' '), 0);
        }
        assert_eq!(text.as_bytes(), b"    ");
    }

    #[test]
    fn a_panel_point_reads_back_the_key_it_landed_on() {
        let rect = Rect::new(10, 20, 200, H as i32);
        for cell in 0..KEYS {
            let (x, y) = key_centre(rect, cell);
            assert_eq!(
                key_at(rect, i32::from(x), i32::from(y), Layer::Abc),
                key_of(Layer::Abc, cell),
                "cell {cell}"
            );
        }
        assert_eq!(key_at(rect, rect.x - 1, rect.y, Layer::Abc), None);
        assert_eq!(key_at(rect, rect.x, rect.bottom(), Layer::Abc), None);
    }

    #[test]
    fn every_key_is_a_full_touch_target() {
        assert!(KEY_H >= iot_core::ui::panel::TOUCH_MIN as i32);
        assert_eq!(H, (KEY_H * ROWS as i32) as i16);
    }

    #[test]
    fn backspace_removes_a_whole_character() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste("中".as_bytes());
        assert_eq!(text.as_bytes(), "中".as_bytes());
        text.edit(Key::Backspace, 0);
        assert!(text.is_empty(), "the three bytes went together");
    }

    #[test]
    fn a_selection_runs_in_either_direction_and_deletes_whole() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste("abc".as_bytes());
        text.select_all();
        let rect = Rect::new(0, 0, 100, 44);
        text.press_at(90, rect);
        text.drag_to(0, rect);
        assert_eq!(text.selected(), Some(&b"abc"[..]));
        assert!(text.delete_selection());
        assert!(text.is_empty());
    }

    #[test]
    fn a_paste_takes_the_prefix_that_fits() {
        let mut text = Text::<4>::default();
        text.paste(b"ab");
        assert!(text.paste(b"cde"));
        assert_eq!(
            text.as_bytes(),
            b"abcd",
            "the head of the clipboard went in"
        );
    }

    #[test]
    fn fitting_counts_the_selection_as_freed_and_stops_on_a_character() {
        let mut text = Text::<4>::default();
        text.paste(b"ab");
        assert_eq!(text.fitting(b"cde"), 2);
        text.select_all();
        assert_eq!(text.fitting(b"cde"), 3, "the selection makes room");
        assert_eq!(text.fitting(b"abcd"), 4);
        assert_eq!(text.fitting(b"abcde"), 4);
    }

    #[test]
    fn a_paste_never_cuts_a_character_in_half() {
        let mut text = Text::<5>::default();
        text.paste(b"ab");
        assert_eq!(text.fitting("中".as_bytes()), 3);
        let mut short = Text::<4>::default();
        short.paste(b"ab");
        assert!(
            !short.paste("中".as_bytes()),
            "two free bytes hold no hanzi"
        );
        assert_eq!(short.as_bytes(), b"ab");
    }

    #[test]
    fn a_paste_replaces_the_selection() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"abc");
        text.select_all();
        assert!(text.paste(b"xy"));
        assert_eq!(text.as_bytes(), b"xy");
    }

    #[test]
    fn the_ime_composes_letters_and_commits_the_first_candidate() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.edit(Key::Ime, 0);
        let mut at = 0;
        for (face, taps) in [(b'9', 4), (b'4', 2), (b'6', 3)] {
            for _ in 0..taps {
                at += 100;
                text.edit(Key::Char(face), at);
            }
        }
        assert_eq!(text.compose(), b"zho");
        text.edit(Key::Candidate(0), 0);
        assert_eq!(text.as_bytes(), "中".as_bytes());
        assert!(!text.composing());
    }

    fn compose_z(text: &mut Text<FIELD_BYTES>) {
        text.edit(Key::Ime, 0);
        let mut at = 0;
        for _ in 0..4 {
            at += 100;
            text.edit(Key::Char(b'9'), at);
        }
        assert_eq!(text.compose(), b"z");
    }

    #[test]
    fn the_strip_follows_the_finger_and_snaps_to_a_cell() {
        let mut text = Text::<FIELD_BYTES>::default();
        compose_z(&mut text);
        let max = text.strip_max();
        assert!(max > 0, "z has more candidates than one window");
        text.slide(-30);
        assert_eq!(text.strip, 30);
        text.slide_end(-30);
        assert_eq!(text.strip, i32::from(STRIP_CELL), "30 px snaps to one cell");
        text.strip = max - 10;
        text.slide_end(-i16::MAX);
        assert_eq!(text.strip, max, "the rail stops at its last window");
        text.strip = 10;
        text.slide(i16::MAX);
        assert_eq!(text.strip, 0, "the rail stops at its head");
        text.edit(Key::Char(b'4'), 20_000);
        assert_eq!(text.strip, 0, "a new letter puts the rail back at its head");
    }

    #[test]
    fn a_later_cell_commits_its_absolute_candidate() {
        let mut text = Text::<FIELD_BYTES>::default();
        compose_z(&mut text);
        text.slide(-STRIP_CELL);
        text.slide_end(-STRIP_CELL);
        assert_eq!(text.strip_start(), 1);
        let found = text.candidates();
        let expected = char::from_u32(found.chars[0]).expect("a candidate");
        text.commit(1);
        let mut buf = [0u8; 4];
        assert_eq!(text.as_bytes(), expected.encode_utf8(&mut buf).as_bytes());
    }

    #[test]
    fn the_script_key_converts_the_whole_field_only_while_chinese_is_on() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste("发中".as_bytes());
        text.edit(Key::Script, 0);
        assert_eq!(text.as_bytes(), "发中".as_bytes(), "EN ignores the hold");
        text.edit(Key::Ime, 0);
        text.edit(Key::Script, 0);
        assert_eq!(text.script(), Script::Traditional);
        assert_eq!(text.as_bytes(), "發中".as_bytes());
        assert_eq!(text.script_face(), "繁".as_bytes());
        text.edit(Key::Script, 0);
        assert_eq!(text.as_bytes(), "发中".as_bytes());
        assert_eq!(text.script_face(), "中".as_bytes());
    }

    #[test]
    fn a_hold_selects_the_word_under_the_finger() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"ab cd");
        let rect = Rect::new(0, 0, 200, 44);
        text.select_word(21, rect);
        assert_eq!(text.selected(), Some(&b"cd"[..]));
        text.lift_selection();
        assert_eq!(text.selected(), Some(&b"cd"[..]), "the word stays selected");
    }

    #[test]
    fn an_end_dragged_across_the_other_still_selects_the_run() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"abcd");
        let rect = Rect::new(0, 0, 200, 44);
        text.select_all();
        text.press_at(3, rect);
        assert_eq!(text.grab(), Some(Side::Left));
        text.drag_to(3 + 6 * 2, rect);
        assert_eq!(text.selected(), Some(&b"cd"[..]));
        text.lift_selection();
        assert_eq!(text.selected(), Some(&b"cd"[..]), "a drag keeps its run");
        text.press_at(3 + 6 * 4, rect);
        assert_eq!(text.grab(), Some(Side::Right), "the nearest end is grabbed");
        text.drag_to(3 + 6, rect);
        assert_eq!(text.selected(), Some(&b"b"[..]), "the ends swap cleanly");
    }

    #[test]
    fn a_press_with_no_run_places_the_caret_and_typing_inserts_there() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"ac");
        let rect = Rect::new(0, 0, 200, 44);
        text.press_at(3 + 6, rect);
        assert_eq!(text.cursor(), 1);
        assert_eq!(text.mode(), Mode::Typing, "a caret keeps the keys up");
        text.push(b'b');
        assert_eq!(text.as_bytes(), b"abc");
        assert_eq!(text.cursor(), 2);
    }

    #[test]
    fn backspace_after_a_press_removes_the_character_before_the_caret() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"ac");
        text.press_at(3 + 6, Rect::new(0, 0, 200, 44));
        text.edit(Key::Backspace, 0);
        assert_eq!(text.as_bytes(), b"c");
        assert_eq!(text.cursor(), 0);
        assert_eq!(text.mode(), Mode::Typing, "the empty caret went with it");
    }

    #[test]
    fn a_press_on_a_run_collapses_it_to_the_caret_under_the_finger() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"abcdef");
        text.select_all();
        assert_eq!(text.mode(), Mode::Selecting);
        let rect = Rect::new(0, 0, 200, 44);
        text.press_at(3 + 6 * 3, rect);
        assert_eq!(text.cursor(), 3);
        assert_eq!(text.mode(), Mode::Selecting, "the bar stays until the lift");
        text.lift_selection();
        assert_eq!(text.selection(), None);
        assert_eq!(text.mode(), Mode::Typing);
        text.push(b'X');
        assert_eq!(text.as_bytes(), b"abcXdef");
    }

    #[test]
    fn a_caret_lands_on_a_character_boundary() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste("中a".as_bytes());
        let rect = Rect::new(0, 0, 200, 44);
        text.press_at(3 + 2, rect);
        assert_eq!(
            text.cursor(),
            0,
            "inside the first byte would split the hanzi"
        );
        text.press_at(text.x_at(3, rect) - 2, rect);
        assert_eq!(text.cursor(), 3, "past the hanzi is its far edge");
    }

    #[test]
    fn a_wordless_hold_keeps_the_bar_and_its_lift_returns_the_keys() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.caret_at(3, Rect::new(0, 0, 200, 44));
        assert_eq!(text.mode(), Mode::Selecting);
        text.lift_selection();
        assert_eq!(text.mode(), Mode::Typing);
    }

    #[test]
    fn a_repeat_cycle_replaces_the_letter_at_the_caret() {
        let mut text = Text::<FIELD_BYTES>::default();
        text.paste(b"xz");
        text.press_at(3 + 6, Rect::new(0, 0, 200, 44));
        let two = Layer::Abc.face(1);
        text.edit(Key::Char(two), 0);
        text.edit(Key::Char(two), 100);
        assert_eq!(text.as_bytes(), b"xbz", "the cycle kept the tail");
    }

    #[test]
    fn a_field_press_places_the_caret_and_a_drag_selects_from_it() {
        let rect = Rect::new(20, 10, 200, 44);
        let mut field = Field::<FIELD_BYTES>::new(7);
        field.text_mut().paste(b"abcd");
        let x = u16::try_from(field.text().x_at(1, field.value_rect(rect))).expect("a panel x");
        field.handle_event(&GestureIntent::Press {
            id: 0,
            tag: 7,
            value: 0,
            x,
            y: 20,
            rect,
        });
        assert_eq!(field.text().cursor(), 1);
        assert_eq!(field.mode(), Mode::Typing);
        let end = u16::try_from(field.text().x_at(3, field.value_rect(rect))).expect("a panel x");
        field.handle_event(&GestureIntent::Drag {
            id: 0,
            tag: 7,
            x: end,
            y: 20,
            at_ms: 20,
            rect,
        });
        assert_eq!(field.selected(), Some(&b"bc"[..]));
        assert_eq!(field.mode(), Mode::Selecting);
    }
}
