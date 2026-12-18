//! The footer's status band: live marks on the right, truncated by priority when narrow.

use crate::shared::snapshot::StatusSnapshot;
use crate::shared::ui::foundation::theme::Theme;
use iot_core::ui::panel::{CONTENT_BOTTOM, MARGIN, RIGHT};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Canvas, Color};

const ICON: isize = 8;
const GAP: isize = 6;
const ICON_TOP: usize = CONTENT_BOTTOM + 2;
const WAVE_COLUMNS: usize = 32;
const WAVE_WIDTH: isize = (WAVE_COLUMNS as isize - 1) * 2 + 1;

/// 1bpp monochrome marks shared by the footer items.
const RECORD: [u8; 8] = [0x00, 0x3C, 0x7E, 0x7E, 0x7E, 0x7E, 0x3C, 0x00];
const CAMERA: [u8; 8] = [0x18, 0x7E, 0x42, 0x5A, 0x5A, 0x42, 0x7E, 0x00];
const PLAY: [u8; 8] = [0x08, 0x0C, 0x0E, 0x0F, 0x0F, 0x0E, 0x0C, 0x08];
const MUTE: [u8; 8] = [0x08, 0x0C, 0x3E, 0x3F, 0x3F, 0x3E, 0x0C, 0x08];

pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    status: &StatusSnapshot,
    theme: &Theme,
    debug: bool,
    fps: u8,
) {
    if !debug && status.is_empty() {
        return;
    }
    let mut right = RIGHT as isize;
    if debug {
        let digits = format_u16(u16::from(fps));
        let mut run = [0u8; 10];
        run[..3].copy_from_slice(b"FPS");
        run[3] = b' ';
        let len = digits.len().min(run.len() - 4);
        run[4..4 + len].copy_from_slice(&digits[..len]);
        let width = canvas.measure(&run[..4 + len]) as isize;
        canvas.set_color(None);
        canvas.draw_text_right(&run[..4 + len], right, CONTENT_BOTTOM);
        right -= width + GAP;
    }
    let items = [
        (
            status.recording,
            &RECORD,
            b"REC".as_slice(),
            theme.recording,
        ),
        (status.camera, &CAMERA, b"CAM".as_slice(), theme.info),
        (status.muted, &MUTE, b"MUTE".as_slice(), theme.warning),
        (status.playing, &PLAY, b"PLAY".as_slice(), theme.playing),
    ];
    for (active, icon, text, color) in items {
        if !active {
            continue;
        }
        let width = ICON + 2 + canvas.measure(text) as isize;
        let Some(left) = reserve(right, width) else {
            canvas.set_color(None);
            return;
        };
        paint_label(canvas, icon, text, color, left);
        right = left - GAP;
    }
    if status.animating()
        && let Some(left) = reserve(right, WAVE_WIDTH)
    {
        let color = if status.recording {
            theme.recording
        } else {
            theme.playing
        };
        wave(canvas, left, &status.waveform, theme, color);
    }
    canvas.set_color(None);
}

fn reserve(right: isize, width: isize) -> Option<isize> {
    let left = right - width;
    (left >= MARGIN as isize).then_some(left)
}

fn paint_label(canvas: &mut Canvas<'_>, icon: &[u8; 8], text: &[u8], color: Color, left: isize) {
    canvas.set_color(Some(color));
    for (row, bits) in icon.iter().enumerate() {
        for column in 0..ICON {
            if bits & (0x80 >> column) != 0 {
                canvas.plot_pixel(left + column, (ICON_TOP + row) as isize);
            }
        }
    }
    canvas.draw_text(text, (left + ICON + 2) as usize, CONTENT_BOTTOM);
}

fn wave(
    canvas: &mut Canvas<'_>,
    left: isize,
    values: &[u8; WAVE_COLUMNS],
    theme: &Theme,
    color: Color,
) {
    let center = (ICON_TOP + 3) as isize;
    canvas.set_color(Some(theme.outline));
    for index in 0..WAVE_COLUMNS {
        canvas.plot_pixel(left + index as isize * 2, center);
    }
    canvas.set_color(Some(color));
    for (index, &value) in values.iter().enumerate() {
        if value == 0 {
            continue;
        }
        let height = 1 + usize::from(value) * 6 / 255;
        let top = center - (height as isize / 2);
        let x = left + index as isize * 2;
        for row in 0..height as isize {
            canvas.plot_pixel(x, top + row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};

    fn render(status: &StatusSnapshot, debug: bool) -> alloc::vec::Vec<u8> {
        let mut frame = alloc::vec![0u8; PANEL_COLUMNS * PANEL_ROWS * 2];
        let mut canvas = Canvas::new(&mut frame, PANEL_COLUMNS, PANEL_ROWS, None);
        draw(&mut canvas, status, &Theme::PANEL, debug, 60);
        frame
    }

    fn lit(frame: &[u8]) -> usize {
        frame
            .chunks_exact(2)
            .enumerate()
            .filter(|(index, pixel)| {
                index / PANEL_COLUMNS >= CONTENT_BOTTOM && pixel.iter().any(|&b| b != 0)
            })
            .count()
    }

    #[test]
    fn an_idle_band_stays_empty_without_the_overlay() {
        assert_eq!(lit(&render(&StatusSnapshot::default(), false)), 0);
        assert!(lit(&render(&StatusSnapshot::default(), true)) > 0);
    }

    #[test]
    fn active_marks_and_wave_draw_inside_the_footer_only() {
        let status = StatusSnapshot {
            recording: true,
            camera: true,
            playing: true,
            muted: true,
            waveform: [200; WAVE_COLUMNS],
        };
        let frame = render(&status, false);
        assert!(lit(&frame) > 0);
        let outside: usize = frame[..CONTENT_BOTTOM * PANEL_COLUMNS * 2]
            .iter()
            .filter(|&&byte| byte != 0)
            .count();
        assert_eq!(outside, 0);
    }

    #[test]
    fn only_capture_and_playback_animate() {
        let mut status = StatusSnapshot::default();
        assert!(!status.animating());
        status.camera = true;
        status.muted = true;
        assert!(!status.animating());
        status.recording = true;
        assert!(status.animating());
        status.recording = false;
        status.playing = true;
        assert!(status.animating());
    }
}
