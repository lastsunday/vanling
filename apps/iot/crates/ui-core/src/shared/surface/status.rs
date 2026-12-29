//! The footer's status band: the clock and fading transient news on the left, fixed slots on
//! the right so live marks and FPS changes never move their neighbours.

use crate::shared::model::{InputMark, LinkMark, SERVER_PAUSE_SECS, TimeOfDay};
use crate::shared::snapshot::{STATUS_WAVE_COLUMNS, StatusSnapshot};
use crate::shared::ui::foundation::theme::Theme;
use crate::surface::FpsSource;
use crate::ui::panel::MARGIN;
use crate::ui::{Canvas, Color};

const ICON: isize = 8;
const ATTITUDE: isize = 10;
const GAP: isize = 3;
const SERVER_W: isize = 13;
const SERVER_BAR_OFFSET: usize = 10;
const SERVER_BAR_ROWS: isize = 2;
const ICON_OFFSET: usize = 2;
const CLOCK_WIDTH: isize = 30;
const FPS_WIDTH: isize = 24;
const FPS_ICON_OFFSET: isize = 0;
const FPS_DIGIT_OFFSET: isize = FPS_ICON_OFFSET + ICON + 4;
const WAVE_COLUMNS: usize = STATUS_WAVE_COLUMNS;
const WAVE_WIDTH: isize = WAVE_COLUMNS as isize * 2;
const WAVE_ROWS: usize = 7;

/// 1bpp monochrome marks shared by the footer items.
const RECORD: [u8; 8] = [0x00, 0x3C, 0x7E, 0x7E, 0x7E, 0x7E, 0x3C, 0x00];
const CAMERA: [u8; 8] = [0x18, 0x7E, 0x42, 0x5A, 0x5A, 0x42, 0x7E, 0x00];
const PLAY: [u8; 8] = [0x08, 0x0C, 0x0E, 0x0F, 0x0F, 0x0E, 0x0C, 0x08];
const BOTH: [u8; 8] = [0x08, 0x0C, 0x4E, 0xEF, 0xEF, 0x4E, 0x0C, 0x08];
const MUTE: [u8; 8] = [0x04, 0x1C, 0xDC, 0xEC, 0xF4, 0xF8, 0x1C, 0x04];
const REMOTE: [u8; 8] = [0x3C, 0x42, 0x99, 0xA5, 0xA5, 0x99, 0x42, 0x3C];
const PANEL: [u8; 8] = [0x7E, 0x42, 0x42, 0x42, 0x42, 0x7E, 0x18, 0x3C];
const UPLOAD: [u8; 8] = [0x18, 0x3C, 0x7E, 0xFF, 0x18, 0x18, 0x18, 0x18];
const DOWNLOAD: [u8; 8] = [0x18, 0x18, 0x18, 0x18, 0xFF, 0x7E, 0x3C, 0x18];
const LINK_UP: [u8; 8] = [0x03, 0x03, 0x0F, 0x0F, 0x3F, 0x3F, 0xFF, 0xFF];
const LINK_JOIN: [u8; 8] = [0x00, 0x00, 0x00, 0xDB, 0xDB, 0x00, 0x00, 0x00];
const LINK_FAIL: [u8; 8] = [0xC3, 0x66, 0x3C, 0x18, 0x18, 0x3C, 0x66, 0xC3];
const SERVER: [u8; 8] = [0x7E, 0x42, 0x7E, 0x7E, 0x42, 0x7E, 0x42, 0x7E];
/// Four-column padlock in the high nibble, painted beside the server mark.
const LOCK: [u8; 8] = [0x00, 0x60, 0x90, 0xF0, 0xF0, 0xF0, 0xF0, 0x00];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slots {
    fps: isize,
    download: isize,
    upload: isize,
    link: isize,
    attitude: isize,
    camera: isize,
    muted: isize,
    activity: isize,
    server: isize,
    wave: isize,
}

impl Slots {
    fn new(right: isize) -> Self {
        let mut right = right;
        let mut take = |width: isize| {
            let left = right - width;
            right = left - GAP;
            left
        };
        let fps = take(FPS_WIDTH);
        let server = take(SERVER_W);
        let download = take(ICON);
        let upload = take(ICON);
        let link = take(ICON);
        let attitude = take(ATTITUDE);
        let camera = take(ICON);
        let muted = take(ICON);
        let activity = take(ICON);
        let wave = take(WAVE_WIDTH);
        Self {
            fps,
            download,
            upload,
            link,
            attitude,
            camera,
            muted,
            activity,
            server,
            wave,
        }
    }

    fn events_end(&self) -> isize {
        self.wave
    }
}

pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    status: &StatusSnapshot,
    theme: &Theme,
    debug: bool,
    fps: u8,
    fps_source: FpsSource,
) {
    let bottom = canvas.content_bottom();
    let right = canvas.width() as isize - MARGIN as isize;
    let slots = Slots::new(right);
    if debug {
        let (icon, color) = match fps_source {
            FpsSource::Panel => (&PANEL, theme.success),
            FpsSource::Remote => (&REMOTE, theme.info),
        };
        paint_icon(canvas, icon, color, slots.fps + FPS_ICON_OFFSET, bottom);
        let text = format_fps(fps);
        canvas.set_color(None);
        canvas.draw_text(&text, (slots.fps + FPS_DIGIT_OFFSET) as usize, bottom);
    }
    if let Some((icon, color)) = link_icon(status.link, theme) {
        paint_icon(canvas, icon, color, slots.link, bottom);
    }
    if let Some((icon, color)) = activity_icon(status.mic_live, status.speaker_live, theme) {
        paint_icon(canvas, icon, color, slots.activity, bottom);
    }
    if status.camera {
        paint_icon(canvas, &CAMERA, theme.info, slots.camera, bottom);
    }
    if status.muted {
        paint_icon(canvas, &MUTE, theme.warning, slots.muted, bottom);
    }
    if status.serving {
        let color = if status.tls {
            theme.success
        } else {
            theme.info
        };
        paint_icon(canvas, &SERVER, color, slots.server, bottom);
        if status.tls {
            paint_icon(canvas, &LOCK, color, slots.server + ICON + 1, bottom);
        }
    } else if status.resume_secs > 0 {
        paint_icon(canvas, &SERVER, theme.warning, slots.server, bottom);
        paint_countdown(canvas, slots.server, status.resume_secs, theme, bottom);
    }
    if let Some(tilt) = status.attitude {
        paint_attitude(canvas, tilt, theme, slots.attitude, bottom);
    }
    // Both arrows stay resident; only their colour follows the sampling window.
    paint_icon(
        canvas,
        &UPLOAD,
        if status.upload {
            theme.success
        } else {
            theme.muted
        },
        slots.upload,
        bottom,
    );
    paint_icon(
        canvas,
        &DOWNLOAD,
        if status.download {
            theme.info
        } else {
            theme.muted
        },
        slots.download,
        bottom,
    );
    if status.animating() {
        wave(canvas, slots.wave, status, theme, bottom);
    }
    draw_left(canvas, status, theme, slots.events_end(), bottom);
    canvas.set_color(None);
}

fn draw_left(
    canvas: &mut Canvas<'_>,
    status: &StatusSnapshot,
    theme: &Theme,
    max_right: isize,
    bottom: usize,
) {
    if let Some(text) = status.clock.map(format_clock) {
        canvas.set_color(None);
        canvas.draw_text(&text, MARGIN, bottom);
    }
    // The clock slot stays reserved, so a late clock never shifts the transient posts.
    let mut cursor = MARGIN as isize + CLOCK_WIDTH + GAP;
    let mut first = true;
    if let Some(mark) = status.input {
        let left = cursor;
        let color = theme.info.with_alpha(status.input_alpha);
        if let Some(width) = draw_input(canvas, mark, color, left, max_right - left, bottom) {
            cursor = left + width;
            first = false;
        }
    }
    if let Some(mark) = status.link_notice {
        let left = if first { cursor } else { cursor + GAP };
        if let Some(text) = fit(canvas, mark.label(), max_right - left) {
            canvas.set_color(Some(link_color(mark, theme).with_alpha(status.link_alpha)));
            canvas.draw_text(text, left as usize, bottom);
        }
    }
}

fn draw_input(
    canvas: &mut Canvas<'_>,
    mark: InputMark,
    color: Color,
    left: isize,
    max_width: isize,
    bottom: usize,
) -> Option<isize> {
    if let InputMark::Remote(remote) = mark {
        let text = fit(canvas, remote.label(), max_width - ICON - 2)?;
        paint_icon(canvas, &REMOTE, color, left, bottom);
        canvas.set_color(Some(color));
        canvas.draw_text(text, (left + ICON + 2) as usize, bottom);
        return Some(ICON + 2 + canvas.measure(text) as isize);
    }
    let text = fit(canvas, mark.label(), max_width)?;
    canvas.set_color(Some(color));
    canvas.draw_text(text, left as usize, bottom);
    Some(canvas.measure(text) as isize)
}

/// The longest prefix of `label` that fits in `max_width`, so posts truncate rather than move slots.
fn fit<'a>(canvas: &Canvas<'_>, label: &'a str, max_width: isize) -> Option<&'a [u8]> {
    let text = label.as_bytes();
    if max_width <= 0 {
        return None;
    }
    if canvas.measure(text) as isize <= max_width {
        return Some(text);
    }
    let mut len = text.len();
    while len > 0 && canvas.measure(&text[..len]) as isize > max_width {
        len -= 1;
    }
    (len > 0).then_some(&text[..len])
}

fn format_clock(time: TimeOfDay) -> [u8; 5] {
    let hour = time.hour % 24;
    let minute = time.minute % 60;
    [
        b'0' + hour / 10,
        b'0' + hour % 10,
        b':',
        b'0' + minute / 10,
        b'0' + minute % 10,
    ]
}

fn format_fps(fps: u8) -> [u8; 2] {
    let value = fps.min(99);
    [b'0' + value / 10, b'0' + value % 10]
}

fn link_color(mark: LinkMark, theme: &Theme) -> Color {
    match mark {
        LinkMark::Up => theme.success,
        LinkMark::Joining => theme.info,
        LinkMark::Failed => theme.danger,
        LinkMark::Off => theme.muted,
    }
}

fn activity_icon(
    mic_live: bool,
    speaker_live: bool,
    theme: &Theme,
) -> Option<(&'static [u8; 8], Color)> {
    match (mic_live, speaker_live) {
        (true, true) => Some((&BOTH, theme.info)),
        (true, false) => Some((&RECORD, theme.recording)),
        (false, true) => Some((&PLAY, theme.playing)),
        (false, false) => None,
    }
}

fn link_icon(mark: Option<LinkMark>, theme: &Theme) -> Option<(&'static [u8; 8], Color)> {
    match mark? {
        LinkMark::Up => Some((&LINK_UP, theme.success)),
        LinkMark::Joining => Some((&LINK_JOIN, theme.info)),
        LinkMark::Failed => Some((&LINK_FAIL, theme.danger)),
        LinkMark::Off => None,
    }
}

fn paint_icon(canvas: &mut Canvas<'_>, icon: &[u8; 8], color: Color, left: isize, bottom: usize) {
    let top = bottom + ICON_OFFSET;
    canvas.set_color(Some(color));
    for (row, bits) in icon.iter().enumerate() {
        for column in 0..ICON {
            if bits & (0x80 >> column) != 0 {
                canvas.plot_pixel(left + column, (top + row) as isize);
            }
        }
    }
}

fn countdown_width(resume_secs: u16) -> isize {
    let total = usize::from(SERVER_PAUSE_SECS);
    let remaining = usize::from(resume_secs.min(SERVER_PAUSE_SECS));
    let width = SERVER_W as usize;
    (remaining * width).div_ceil(total) as isize
}

fn paint_countdown(
    canvas: &mut Canvas<'_>,
    left: isize,
    resume_secs: u16,
    theme: &Theme,
    bottom: usize,
) {
    let top = bottom + SERVER_BAR_OFFSET;
    canvas.set_color(Some(theme.warning));
    for column in 0..countdown_width(resume_secs) {
        for row in 0..SERVER_BAR_ROWS {
            canvas.plot_pixel(left + column, (top + row as usize) as isize);
        }
    }
}

fn attitude_offset(deg_x10: i16) -> isize {
    let value = i32::from(deg_x10).clamp(-450, 450);
    let magnitude = value.abs();
    let offset = if magnitude < 75 {
        0
    } else {
        ((magnitude + 75) / 150).min(3)
    };
    if value < 0 {
        -offset as isize
    } else {
        offset as isize
    }
}

fn paint_attitude(
    canvas: &mut Canvas<'_>,
    tilt: [i16; 3],
    theme: &Theme,
    left: isize,
    bottom: usize,
) {
    let top = (bottom + ICON_OFFSET) as isize;
    let last = ATTITUDE - 1;
    canvas.set_color(Some(theme.outline));
    for offset in 0..ATTITUDE {
        canvas.plot_pixel(left + offset, top);
        canvas.plot_pixel(left + offset, top + last);
        canvas.plot_pixel(left, top + offset);
        canvas.plot_pixel(left + last, top + offset);
    }
    let dot = left + (ATTITUDE - 2) / 2;
    let dot_top = top + (ATTITUDE - 2) / 2;
    canvas.plot_pixel(dot, dot_top);
    let x = dot + attitude_offset(tilt[0]);
    let y = dot_top + attitude_offset(tilt[1]);
    canvas.set_color(Some(theme.info));
    for row in 0..2 {
        for column in 0..2 {
            canvas.plot_pixel(x + column, y + row);
        }
    }
}

fn wave(
    canvas: &mut Canvas<'_>,
    left: isize,
    status: &StatusSnapshot,
    theme: &Theme,
    bottom: usize,
) {
    let center = (bottom + ICON_OFFSET + 3) as isize;
    canvas.set_color(Some(theme.outline));
    for offset in 0..WAVE_WIDTH {
        canvas.plot_pixel(left + offset, center);
    }
    for index in 0..WAVE_COLUMNS {
        let x = left + index as isize * 2;
        paint_bar(
            canvas,
            x,
            status.playback_wave[index],
            theme.playing,
            center,
        );
        paint_bar(
            canvas,
            x + 1,
            status.recording_wave[index],
            theme.recording,
            center,
        );
    }
}

fn bar_height(value: u8) -> usize {
    if value == 0 {
        return 0;
    }
    (usize::from(value) * WAVE_ROWS).div_ceil(usize::from(u8::MAX))
}

fn paint_bar(canvas: &mut Canvas<'_>, x: isize, value: u8, color: Color, center: isize) {
    let height = bar_height(value);
    if height == 0 {
        return;
    }
    let top = center - height as isize / 2;
    canvas.set_color(Some(color));
    for row in 0..height as isize {
        canvas.plot_pixel(x, top + row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::input::SwipeDirection;
    use crate::light::rgb565;
    use crate::shared::model::{ButtonMark, InputMark, RemoteMark, TouchMark};
    use crate::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS, PANEL_ROWS, RIGHT};

    const ICON_TOP: usize = CONTENT_BOTTOM + ICON_OFFSET;
    const SERVER_BAR_TOP: usize = CONTENT_BOTTOM + SERVER_BAR_OFFSET;

    fn render_with_fps(status: &StatusSnapshot, debug: bool, fps: u8) -> alloc::vec::Vec<u8> {
        render_with_source(status, debug, fps, FpsSource::Panel)
    }

    fn render_with_source(
        status: &StatusSnapshot,
        debug: bool,
        fps: u8,
        source: FpsSource,
    ) -> alloc::vec::Vec<u8> {
        let mut frame = alloc::vec![0u8; PANEL_COLUMNS * PANEL_ROWS * 2];
        let mut canvas = Canvas::new(&mut frame, PANEL_COLUMNS, PANEL_ROWS, None);
        draw(&mut canvas, status, &Theme::PANEL, debug, fps, source);
        frame
    }

    fn render(status: &StatusSnapshot, debug: bool) -> alloc::vec::Vec<u8> {
        render_with_fps(status, debug, 60)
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

    fn outside_footer(frame: &[u8]) -> usize {
        frame[..CONTENT_BOTTOM * PANEL_COLUMNS * 2]
            .iter()
            .filter(|&&byte| byte != 0)
            .count()
    }

    fn pixel(frame: &[u8], x: usize, y: usize) -> [u8; 2] {
        let offset = (y * PANEL_COLUMNS + x) * 2;
        [frame[offset], frame[offset + 1]]
    }

    #[test]
    fn slots_keep_server_left_of_fps_and_activity_next_to_the_wave() {
        let slots = Slots::new(RIGHT as isize);
        assert_eq!(slots.server + SERVER_W + GAP, slots.fps);
        assert_eq!(slots.download + ICON + GAP, slots.server);
        assert_eq!(slots.upload + ICON + GAP, slots.download);
        assert_eq!(slots.link + ICON + GAP, slots.upload);
        assert_eq!(slots.attitude + ATTITUDE + GAP, slots.link);
        assert_eq!(slots.camera + ICON + GAP, slots.attitude);
        assert_eq!(slots.muted + ICON + GAP, slots.camera);
        assert_eq!(slots.activity + ICON + GAP, slots.muted);
        assert_eq!(slots.wave + WAVE_WIDTH + GAP, slots.activity);
        assert_eq!(slots.fps + FPS_WIDTH, RIGHT as isize);
        assert_eq!(FPS_ICON_OFFSET, 0);
        assert_eq!(FPS_DIGIT_OFFSET + 12, FPS_WIDTH);
        let longest_event = b"SWIPE RIGHT";
        assert!(
            MARGIN as isize + CLOCK_WIDTH + GAP + longest_event.len() as isize * 6
                <= slots.events_end(),
            "the longest transient label must clear the fixed slots"
        );
    }

    #[test]
    fn the_server_and_tls_marks_stay_inside_the_slot_left_of_fps() {
        let slots = Slots::new(RIGHT as isize);
        let status = StatusSnapshot {
            serving: true,
            tls: true,
            ..StatusSnapshot::default()
        };
        let frame = render(&status, false);
        let idle = render(&StatusSnapshot::default(), false);
        let left = slots.server as usize;
        let right = left + SERVER_W as usize;
        assert!(right <= slots.fps as usize);
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if !(left..right).contains(&x) {
                    assert_eq!(
                        pixel(&frame, x, y),
                        pixel(&idle, x, y),
                        "server mark escaped its slot at ({x},{y})"
                    );
                }
            }
        }
        let http = render(
            &StatusSnapshot {
                serving: true,
                tls: false,
                ..StatusSnapshot::default()
            },
            false,
        );
        assert_ne!(frame, idle);
        assert_ne!(frame, http, "the TLS lock must draw in the slot");
    }

    #[test]
    fn a_paused_server_draws_a_shrinking_countdown_inside_its_slot() {
        let slots = Slots::new(RIGHT as isize);
        let left = slots.server as usize;
        let right = left + SERVER_W as usize;
        let render_paused = |secs| {
            render(
                &StatusSnapshot {
                    resume_secs: secs,
                    ..StatusSnapshot::default()
                },
                false,
            )
        };
        let idle = render(&StatusSnapshot::default(), false);
        let full = render_paused(SERVER_PAUSE_SECS);
        let half = render_paused(SERVER_PAUSE_SECS / 2);
        let last = render_paused(1);
        let stopped = render_paused(0);
        let bar_rows = SERVER_BAR_TOP..SERVER_BAR_TOP + SERVER_BAR_ROWS as usize;
        let bar_pixels = |frame: &[u8]| {
            let mut count = 0;
            for y in bar_rows.clone() {
                for x in left..right {
                    if pixel(frame, x, y) != [0, 0] {
                        count += 1;
                    }
                }
            }
            count
        };

        assert_eq!(bar_pixels(&full), 13 * 2);
        assert_eq!(bar_pixels(&half), 7 * 2);
        assert_eq!(bar_pixels(&last), 2);
        assert_eq!(bar_pixels(&stopped), 0);
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if (left..right).contains(&x) {
                    continue;
                }
                assert_eq!(
                    pixel(&full, x, y),
                    pixel(&idle, x, y),
                    "the pause countdown escaped its slot at ({x},{y})"
                );
            }
        }
        assert_ne!(full, idle, "a paused server keeps its mark");
    }

    #[test]
    fn an_idle_band_draws_only_the_grey_traffic_arrows() {
        let frame = render(&StatusSnapshot::default(), false);
        let slots = Slots::new(RIGHT as isize);
        let muted = rgb565(Theme::PANEL.muted.rgb888()).to_be_bytes();
        let mut grey = 0;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                let value = pixel(&frame, x, y);
                if value.iter().all(|&byte| byte == 0) {
                    continue;
                }
                assert_eq!(value, muted, "idle pixel ({x},{y}) is not grey");
                let in_upload = (slots.upload..slots.upload + ICON).contains(&(x as isize));
                let in_download = (slots.download..slots.download + ICON).contains(&(x as isize));
                assert!(
                    in_upload || in_download,
                    "idle pixel ({x},{y}) escaped arrows"
                );
                grey += 1;
            }
        }
        assert!(grey > 0);
        assert_ne!(render(&StatusSnapshot::default(), true), frame);
    }

    #[test]
    fn active_marks_and_wave_draw_inside_the_footer_only() {
        let status = StatusSnapshot {
            recording: true,
            camera: true,
            playing: true,
            muted: true,
            attitude: Some([120, -80, 300]),
            recording_wave: [180; WAVE_COLUMNS],
            playback_wave: [200; WAVE_COLUMNS],
            ..StatusSnapshot::default()
        };
        let frame = render(&status, false);
        assert!(lit(&frame) > 0);
        assert_eq!(outside_footer(&frame), 0);
    }

    #[test]
    fn clock_news_and_link_icon_stay_inside_the_footer() {
        let status = StatusSnapshot {
            recording: true,
            camera: true,
            playing: true,
            muted: true,
            upload: true,
            download: true,
            input: Some(InputMark::Touch(TouchMark::Swipe(SwipeDirection::Right))),
            input_alpha: 255,
            link_notice: Some(LinkMark::Failed),
            link_alpha: 255,
            clock: Some(TimeOfDay {
                hour: 23,
                minute: 59,
                second: 30,
            }),
            link: Some(LinkMark::Up),
            attitude: Some([0, 0, 0]),
            playback_wave: [200; WAVE_COLUMNS],
            recording_wave: [200; WAVE_COLUMNS],
            mic_live: true,
            speaker_live: true,
            ..StatusSnapshot::default()
        };
        let frame = render(&status, true);
        assert!(lit(&frame) > 0);
        assert_eq!(outside_footer(&frame), 0);
    }

    #[test]
    fn fps_uses_a_two_digit_slot_without_moving_other_slots() {
        let status = StatusSnapshot {
            link: Some(LinkMark::Up),
            clock: Some(TimeOfDay {
                hour: 12,
                minute: 0,
                second: 0,
            }),
            ..StatusSnapshot::default()
        };
        let five = render_with_fps(&status, true, 5);
        let sixty = render_with_fps(&status, true, 60);
        let slots = Slots::new(RIGHT as isize);
        let fps_left = slots.fps as usize;
        let fps_right = fps_left + FPS_WIDTH as usize;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if (fps_left..fps_right).contains(&x) {
                    continue;
                }
                assert_eq!(
                    pixel(&five, x, y),
                    pixel(&sixty, x, y),
                    "pixel ({x},{y}) moved with the FPS digits"
                );
            }
        }
        assert_ne!(five, sixty);
    }

    #[test]
    fn fps_source_changes_only_the_source_icon_inside_the_fps_slot() {
        let status = StatusSnapshot {
            link: Some(LinkMark::Up),
            ..StatusSnapshot::default()
        };
        let panel = render_with_source(&status, true, 60, FpsSource::Panel);
        let remote = render_with_source(&status, true, 60, FpsSource::Remote);
        let slots = Slots::new(RIGHT as isize);
        let fps_left = slots.fps as usize;
        let fps_right = fps_left + FPS_WIDTH as usize;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if (fps_left..fps_right).contains(&x) {
                    continue;
                }
                assert_eq!(
                    pixel(&panel, x, y),
                    pixel(&remote, x, y),
                    "pixel ({x},{y}) moved with the FPS source"
                );
            }
        }
        let digits = slots.fps as usize + FPS_DIGIT_OFFSET as usize;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in digits..fps_right {
                assert_eq!(
                    pixel(&panel, x, y),
                    pixel(&remote, x, y),
                    "the FPS digits changed with the source at ({x},{y})"
                );
            }
        }
        let panel_color = rgb565(Theme::PANEL.success.rgb888()).to_be_bytes();
        let remote_color = rgb565(Theme::PANEL.info.rgb888()).to_be_bytes();
        let text_color = rgb565(Theme::PANEL.foreground.rgb888()).to_be_bytes();
        let mut panel_lit = false;
        let mut remote_lit = false;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in fps_left..digits {
                let p = pixel(&panel, x, y);
                let r = pixel(&remote, x, y);
                if p != [0, 0] {
                    assert_eq!(p, panel_color, "panel icon colour at ({x},{y})");
                    panel_lit = true;
                }
                if r != [0, 0] {
                    assert_eq!(r, remote_color, "remote icon colour at ({x},{y})");
                    remote_lit = true;
                }
            }
            for x in digits..fps_right {
                let p = pixel(&panel, x, y);
                if p != [0, 0] {
                    assert_eq!(p, text_color, "FPS digits stay foreground at ({x},{y})");
                }
            }
        }
        assert!(panel_lit && remote_lit, "both source icons must be drawn");
        assert_ne!(panel, remote, "the source icons must be distinct");
    }

    #[test]
    fn active_status_marks_do_not_move_their_neighbours() {
        let base = StatusSnapshot {
            link: Some(LinkMark::Up),
            ..StatusSnapshot::default()
        };
        let busy = StatusSnapshot {
            recording: true,
            camera: true,
            muted: true,
            playing: true,
            ..base
        };
        let quiet = render_with_fps(&base, true, 60);
        let active = render_with_fps(&busy, true, 60);
        let slots = Slots::new(RIGHT as isize);
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in slots.link as usize..slots.link as usize + ICON as usize {
                assert_eq!(pixel(&quiet, x, y), pixel(&active, x, y));
            }
            for x in slots.fps as usize..slots.fps as usize + FPS_WIDTH as usize {
                assert_eq!(pixel(&quiet, x, y), pixel(&active, x, y));
            }
        }
        assert!(
            quiet[CONTENT_BOTTOM * PANEL_COLUMNS * 2..]
                != active[CONTENT_BOTTOM * PANEL_COLUMNS * 2..],
            "the active marks must still reach the footer"
        );
        assert_eq!(outside_footer(&active), 0);
    }

    #[test]
    fn a_late_clock_does_not_shift_the_transient_post() {
        let status = StatusSnapshot {
            input: Some(InputMark::Touch(TouchMark::Swipe(SwipeDirection::Right))),
            input_alpha: 255,
            ..StatusSnapshot::default()
        };
        let clocked = StatusSnapshot {
            clock: Some(TimeOfDay {
                hour: 12,
                minute: 34,
                second: 0,
            }),
            ..status
        };
        let without = render(&status, false);
        let with = render(&clocked, false);
        let events_left = (MARGIN as usize) + CLOCK_WIDTH as usize + GAP as usize;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in events_left..PANEL_COLUMNS {
                assert_eq!(
                    pixel(&without, x, y),
                    pixel(&with, x, y),
                    "the clock moved the post at ({x},{y})"
                );
            }
        }
        assert_ne!(without, with);
    }

    #[test]
    fn the_wave_bars_scale_linearly_with_peak_amplitude() {
        use crate::drivers::audio::{FULL_SCALE_LSB, wave_level};

        assert_eq!(bar_height(0), 0, "silence keeps the band clear");
        assert_eq!(bar_height(1), 1, "any audible column draws one row");
        assert_eq!(bar_height(64), 2, "a quarter of full scale");
        assert_eq!(bar_height(128), 4, "half of full scale");
        assert_eq!(bar_height(255), WAVE_ROWS, "full scale fills the wave rows");
        let normal = bar_height(wave_level(23_000));
        assert_eq!(
            normal, 5,
            "the mixer's usual -3 dBFS peak stays below the ceiling"
        );
        assert_eq!(bar_height(wave_level(FULL_SCALE_LSB)), WAVE_ROWS);
        let mut previous = 0;
        for value in 0..=u8::MAX {
            let height = bar_height(value);
            assert!(
                height >= previous && height <= WAVE_ROWS,
                "value {value} drew {height}, previous {previous}"
            );
            previous = height;
        }
    }

    #[test]
    fn both_channels_share_one_waveform_with_play_left_and_record_right() {
        let slots = Slots::new(RIGHT as isize);
        let wave_left = slots.wave as usize;
        let playing = Theme::PANEL.playing.packed().to_be_bytes();
        let recording = Theme::PANEL.recording.packed().to_be_bytes();

        let only_play = StatusSnapshot {
            playing: true,
            playback_wave: [200; WAVE_COLUMNS],
            ..StatusSnapshot::default()
        };
        let only_record = StatusSnapshot {
            recording: true,
            recording_wave: [200; WAVE_COLUMNS],
            ..StatusSnapshot::default()
        };
        let both = StatusSnapshot {
            recording: true,
            playing: true,
            recording_wave: [180; WAVE_COLUMNS],
            playback_wave: [200; WAVE_COLUMNS],
            ..StatusSnapshot::default()
        };

        let play_frame = render(&only_play, false);
        let record_frame = render(&only_record, false);
        let both_frame = render(&both, false);
        let (mut play_even, mut play_odd, mut record_even, mut record_odd) = (0, 0, 0, 0);
        let (mut both_play, mut both_record) = (0, 0);
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in wave_left..wave_left + WAVE_WIDTH as usize {
                let even = (x - wave_left) % 2 == 0;
                if pixel(&play_frame, x, y) == playing {
                    if even { play_even += 1 } else { play_odd += 1 }
                }
                if pixel(&record_frame, x, y) == recording {
                    if even {
                        record_even += 1
                    } else {
                        record_odd += 1
                    }
                }
                if pixel(&both_frame, x, y) == playing {
                    both_play += 1;
                }
                if pixel(&both_frame, x, y) == recording {
                    both_record += 1;
                }
            }
        }
        assert!(play_even > 0 && play_odd == 0);
        assert!(record_odd > 0 && record_even == 0);
        assert!(both_play > 0 && both_record > 0);
    }

    #[test]
    fn a_button_gesture_and_a_fading_post_keep_their_positions() {
        let mut status = StatusSnapshot {
            input: Some(InputMark::Button(ButtonMark::DoubleClick)),
            input_alpha: 255,
            ..StatusSnapshot::default()
        };
        let full = render_with_fps(&status, false, 60);
        status.input_alpha = 96;
        let faded = render_with_fps(&status, false, 60);
        assert_ne!(full, faded);
        let lit_full = full
            .chunks_exact(2)
            .enumerate()
            .filter(|(_, p)| p.iter().any(|&b| b != 0))
            .map(|(index, _)| index % PANEL_COLUMNS)
            .collect::<alloc::vec::Vec<_>>();
        let lit_faded = faded
            .chunks_exact(2)
            .enumerate()
            .filter(|(_, p)| p.iter().any(|&b| b != 0))
            .map(|(index, _)| index % PANEL_COLUMNS)
            .collect::<alloc::vec::Vec<_>>();
        assert_eq!(lit_full, lit_faded);
        assert_eq!(outside_footer(&faded), 0);
    }

    fn attitude(render: &[u8]) -> [(usize, usize); 4] {
        let info = Theme::PANEL.info.packed().to_be_bytes();
        let mut points = [(0usize, 0usize); 4];
        let mut len = 0;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if pixel(render, x, y) == info {
                    assert!(
                        len < points.len(),
                        "more than one four-pixel dot at ({x},{y})"
                    );
                    points[len] = (x, y);
                    len += 1;
                }
            }
        }
        assert_eq!(len, 4, "the gravity dot must keep its four pixels");
        points
    }

    fn boxed(x: usize, y: usize) -> [(usize, usize); 4] {
        [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
    }

    #[test]
    fn the_attitude_level_places_a_centered_dot_on_a_centered_frame() {
        let slots = Slots::new(RIGHT as isize);
        let top = ICON_TOP;
        let left = slots.attitude as usize;
        let idle = render(&StatusSnapshot::default(), false);
        let level = render(
            &StatusSnapshot {
                attitude: Some([0, 0, 0]),
                ..StatusSnapshot::default()
            },
            false,
        );
        assert_eq!(outside_footer(&level), 0);
        assert_eq!(attitude(&level), boxed(left + 4, top + 4));
        for x in left..left + ATTITUDE as usize {
            for y in top..top + ATTITUDE as usize {
                let changed = pixel(&idle, x, y) != pixel(&level, x, y);
                let edge = x == left
                    || x == left + ATTITUDE as usize - 1
                    || y == top
                    || y == top + ATTITUDE as usize - 1;
                let dot = (left + 4..left + 6).contains(&x) && (top + 4..top + 6).contains(&y);
                assert_eq!(
                    changed,
                    edge || dot,
                    "painted outside the frame or dot at ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn the_attitude_dot_follows_roll_and_pitch_and_ignores_yaw() {
        let slots = Slots::new(RIGHT as isize);
        let left = slots.attitude as usize;
        let top = ICON_TOP;
        let frame = |tilt| {
            render(
                &StatusSnapshot {
                    attitude: Some(tilt),
                    ..StatusSnapshot::default()
                },
                false,
            )
        };
        let level = frame([0, 0, 0]);
        assert_eq!(
            attitude(&frame([0, 0, 900])),
            attitude(&level),
            "yaw rotated the level icon"
        );
        assert_eq!(
            attitude(&frame([74, -74, -900])),
            attitude(&level),
            "sub-step tilt moved the dot"
        );
        assert_eq!(attitude(&frame([450, 0, 0])), boxed(left + 7, top + 4));
        assert_eq!(attitude(&frame([-450, 0, 0])), boxed(left + 1, top + 4));
        assert_eq!(attitude(&frame([0, 450, 0])), boxed(left + 4, top + 7));
        assert_eq!(attitude(&frame([0, -450, 0])), boxed(left + 4, top + 1));
        assert_eq!(attitude(&frame([150, -150, 0])), boxed(left + 5, top + 3));
        assert_eq!(attitude(&frame([450, 450, 0])), boxed(left + 7, top + 7));
        assert_eq!(
            attitude(&frame([900, -900, 0])),
            attitude(&frame([450, -450, 0]))
        );
        let right = frame([450, 0, 0]);
        assert_eq!(
            pixel(&right, left + 4, top + 4),
            Theme::PANEL.outline.packed().to_be_bytes()
        );
    }

    #[test]
    fn traffic_arrows_stay_fixed_and_change_colour_when_active() {
        let idle = render(&StatusSnapshot::default(), false);
        let upload = render(
            &StatusSnapshot {
                upload: true,
                ..StatusSnapshot::default()
            },
            false,
        );
        let download = render(
            &StatusSnapshot {
                download: true,
                ..StatusSnapshot::default()
            },
            false,
        );
        let slots = Slots::new(RIGHT as isize);
        let success = rgb565(Theme::PANEL.success.rgb888()).to_be_bytes();
        let info = rgb565(Theme::PANEL.info.rgb888()).to_be_bytes();
        let muted = rgb565(Theme::PANEL.muted.rgb888()).to_be_bytes();
        let upload_left = slots.upload as usize;
        let download_left = slots.download as usize;
        let (mut upload_active, mut download_active) = (0, 0);
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                let in_upload = (upload_left..upload_left + ICON as usize).contains(&x);
                let in_download = (download_left..download_left + ICON as usize).contains(&x);
                let grey = pixel(&idle, x, y);
                if in_upload {
                    let expected = if grey == muted { success } else { grey };
                    assert_eq!(pixel(&upload, x, y), expected);
                    assert_eq!(pixel(&download, x, y), grey);
                    if grey == muted {
                        upload_active += 1;
                    }
                } else if in_download {
                    let expected = if grey == muted { info } else { grey };
                    assert_eq!(pixel(&download, x, y), expected);
                    assert_eq!(pixel(&upload, x, y), grey);
                    if grey == muted {
                        download_active += 1;
                    }
                } else {
                    assert_eq!(pixel(&idle, x, y), pixel(&upload, x, y));
                    assert_eq!(pixel(&idle, x, y), pixel(&download, x, y));
                }
            }
        }
        assert!(upload_active > 0 && download_active > 0);
    }

    #[test]
    fn a_remote_post_uses_an_icon_and_stays_before_the_fixed_slots() {
        let slots = Slots::new(RIGHT as isize);
        let base = render(&StatusSnapshot::default(), false);
        let full = render(
            &StatusSnapshot {
                input: Some(InputMark::Remote(RemoteMark::Reboot)),
                input_alpha: 255,
                ..StatusSnapshot::default()
            },
            false,
        );
        let mut changed = 0;
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                if pixel(&base, x, y) != pixel(&full, x, y) {
                    changed += 1;
                    assert!(
                        (x as isize) < slots.events_end(),
                        "remote mark reached a fixed slot at {x}"
                    );
                }
            }
        }
        assert!(changed > 0);
        let faded = render(
            &StatusSnapshot {
                input: Some(InputMark::Remote(RemoteMark::Reboot)),
                input_alpha: 96,
                ..StatusSnapshot::default()
            },
            false,
        );
        for y in CONTENT_BOTTOM..PANEL_ROWS {
            for x in 0..PANEL_COLUMNS {
                let full_lit = pixel(&full, x, y).iter().any(|&byte| byte != 0);
                let faded_lit = pixel(&faded, x, y).iter().any(|&byte| byte != 0);
                assert_eq!(
                    full_lit, faded_lit,
                    "fading moved or dropped the remote mark at ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn only_capture_and_playback_animate() {
        let mut status = StatusSnapshot::default();
        assert!(!status.animating());
        status.camera = true;
        status.muted = true;
        status.upload = true;
        status.download = true;
        status.attitude = Some([0, 0, 0]);
        assert!(!status.animating());
        status.recording = true;
        assert!(status.animating());
        status.recording = false;
        status.playing = true;
        assert!(status.animating());
        status.playing = false;
        status.mic_live = true;
        assert!(status.animating());
        status.mic_live = false;
        status.speaker_live = true;
        assert!(status.animating());
    }

    #[test]
    fn the_mute_mark_is_a_slashed_speaker_not_a_play_triangle() {
        let slots = Slots::new(RIGHT as isize);
        let warning = rgb565(Theme::PANEL.warning.rgb888()).to_be_bytes();
        let idle = render(&StatusSnapshot::default(), false);
        let muted = render(
            &StatusSnapshot {
                muted: true,
                ..StatusSnapshot::default()
            },
            false,
        );
        let left = slots.muted as usize;
        let mut lit = 0;
        for row in 0..8 {
            for col in 0..8 {
                let expected = MUTE[row] & (0x80 >> col) != 0;
                let value = pixel(&muted, left + col, ICON_TOP + row);
                if expected {
                    assert_eq!(value, warning, "mute glyph pixel ({col},{row})");
                    lit += 1;
                } else {
                    assert_eq!(
                        value,
                        pixel(&idle, left + col, ICON_TOP + row),
                        "mute glyph escaped its bitmap at ({col},{row})"
                    );
                }
            }
        }
        assert!(lit > 0);
        assert_ne!(MUTE, PLAY, "MUTE must not reuse the play triangle");
        // The speaker silhouette is crossed by a diagonal slash (background gap) rather than
        // staying solid like the old right-pointing triangle.
        assert_eq!(MUTE[2] & 0x20, 0, "slash gap on the third row");
        assert_eq!(MUTE[3] & 0x10, 0, "slash gap on the fourth row");
        assert_eq!(MUTE[4] & 0x08, 0, "slash gap on the fifth row");
        assert_eq!(MUTE[5] & 0x04, 0, "slash gap on the sixth row");
    }

    #[test]
    fn the_activity_slot_follows_live_microphone_and_speaker_response() {
        let slots = Slots::new(RIGHT as isize);
        let recording = Theme::PANEL.recording.packed().to_be_bytes();
        let playing = Theme::PANEL.playing.packed().to_be_bytes();
        let info = Theme::PANEL.info.packed().to_be_bytes();
        let states = [
            StatusSnapshot::default(),
            StatusSnapshot {
                mic_live: true,
                ..StatusSnapshot::default()
            },
            StatusSnapshot {
                speaker_live: true,
                ..StatusSnapshot::default()
            },
            StatusSnapshot {
                mic_live: true,
                speaker_live: true,
                ..StatusSnapshot::default()
            },
            StatusSnapshot {
                recording: true,
                playing: true,
                ..StatusSnapshot::default()
            },
        ];
        let frames = states.map(|state| render(&state, false));
        let left = slots.activity as usize;
        let right = left + ICON as usize;
        let mut counts = [[0usize; 3]; 5];
        for (index, frame) in frames.iter().enumerate() {
            for y in CONTENT_BOTTOM..PANEL_ROWS {
                for x in left..right {
                    let value = pixel(frame, x, y);
                    if value == recording {
                        counts[index][0] += 1;
                    }
                    if value == playing {
                        counts[index][1] += 1;
                    }
                    if value == info {
                        counts[index][2] += 1;
                    }
                }
            }
        }
        assert_eq!(counts[0], [0, 0, 0], "idle leaves the slot empty");
        assert!(
            counts[1][0] > 0 && counts[1][1] == 0 && counts[1][2] == 0,
            "a live microphone draws REC without a recording phase"
        );
        assert!(
            counts[2][1] > 0 && counts[2][0] == 0 && counts[2][2] == 0,
            "a live speaker draws PLAY without a playback phase"
        );
        assert!(
            counts[3][2] > 0 && counts[3][0] == 0 && counts[3][1] == 0,
            "both-active has its own glyph and colour"
        );
        assert_eq!(
            counts[4],
            [0, 0, 0],
            "logical phases without a live response leave the slot empty"
        );
        assert_ne!(frames[1], frames[2]);
        assert_ne!(frames[2], frames[3]);
        assert_ne!(frames[1], frames[3]);
    }
}
