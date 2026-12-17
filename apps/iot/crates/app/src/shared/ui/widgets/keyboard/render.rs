use iot_core::ui::panel::GLYPH;
use iot_core::ui::{Canvas, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::Key;
use crate::shared::intent::Layer;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::widgets::paint;

use super::grid::{COLUMNS, H, KEY_H, KEYS, TAG, key_of, key_width};
use super::text::Text;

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
