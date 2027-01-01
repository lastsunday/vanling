//! The Files page: the device's file browser, its compact row controls and its two-step edits.

use crate::ui::font::{Chars, Metrics};
use crate::ui::panel::{LINE, PANEL_COLUMNS, TOUCH_MIN};
use crate::ui::text::{Fmt, write_u16};
use crate::ui::{Canvas, Children, NodeId, PaintScreen, Rect, Row, Style, Ui, Widget};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::model::{FILE_ROWS, FileError};
use crate::shared::page::{self, Body, Caption, FILL, Fit, Title, theme};
use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, Service};
use crate::shared::snapshot::{FileDialog, FileRow, FilesSnapshot, FrameSnapshot, PageContext};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::{ButtonKind, CORNER, Theme};
use crate::shared::ui::interaction::scroll::BAR;
use crate::shared::ui::widgets::keyboard;
use crate::shared::ui::widgets::{ContextMenu, Dialog, Divider, Paint, TextField, dialog, paint};

pub const ROW_H: i16 = TOUCH_MIN as i16;
pub const ACTION_W: i16 = 56;
pub const ACTIONS_W: i16 = ACTION_W * 2;
pub const METRICS_H: i16 = LINE as i16;
pub const LIST_H: i16 = ROW_H * FILE_ROWS as i16;
pub const GAP: i16 = 4;
pub const TOOLBAR_H: i16 = 48;
pub const TOOLBAR_UP_W: i16 = 48;
pub const TOOLBAR_NEW_W: i16 = 64;
pub const TOOLBAR_PAGE_W: i16 = 48;
pub const TOOLBAR_REFRESH_W: i16 = 48;
/// The browser rows span the page's content width, leaving room for the scroll bar.
pub const ROW_W: i16 = page::CONTENT_W;
/// One pixel of marquee travel per this many milliseconds.
pub const MARQUEE_MS: u16 = 30;
pub const MARQUEE_GAP: i16 = 18;
pub const NAME_FONT: u16 = Metrics::ROOT as u16;
pub const ROW_PAD_X: i16 = 4;
const _: () = assert!(ROW_W + page::MARGIN + 2 * BAR == PANEL_COLUMNS as i16);

/// Toolbar and field tags. Rows and their actions live in disjoint ranges so a row's tag
/// never collides with another row's control.
pub const TAG_REFRESH: u16 = 1;
pub const TAG_UP: u16 = 2;
pub const TAG_NEW: u16 = 3;
pub const TAG_PREV: u16 = 4;
pub const TAG_NEXT: u16 = 5;
pub const TAG_DIALOG: u16 = 6;
pub const TAG_FIELD: u16 = 7;
pub const TAG_MENU: u16 = 8;
pub const TAG_MENU_DISMISS: u16 = 9;
pub const TAG_PAGE: u16 = 10;
pub const TAG_ROW_BASE: u16 = 20;
pub const TAG_DELETE_BASE: u16 = 30;
pub const TAG_RENAME_BASE: u16 = 40;

pub const fn row_tag(index: u8) -> u16 {
    TAG_ROW_BASE + index as u16
}

pub const fn delete_tag(index: u8) -> u16 {
    TAG_DELETE_BASE + index as u16
}

pub const fn rename_tag(index: u8) -> u16 {
    TAG_RENAME_BASE + index as u16
}

/// The row a row-content tag names, if it is one.
pub fn row_of_tag(tag: u16) -> Option<u8> {
    (TAG_ROW_BASE..TAG_ROW_BASE + FILE_ROWS as u16)
        .contains(&tag)
        .then(|| (tag - TAG_ROW_BASE) as u8)
}

/// The action a tap tag names, decoded once so the service and its tests agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Refresh,
    Up,
    NewFolder,
    PrevPage,
    NextPage,
    Row(u8),
    Delete(u8),
    Rename(u8),
    MenuRow,
    MenuDismiss,
    Field,
    DialogOk,
    DialogCancel,
    DialogCard,
}

pub fn action_of(tag: u16) -> Option<FileAction> {
    Some(match tag {
        TAG_REFRESH => FileAction::Refresh,
        TAG_UP => FileAction::Up,
        TAG_NEW => FileAction::NewFolder,
        TAG_PREV => FileAction::PrevPage,
        TAG_NEXT => FileAction::NextPage,
        TAG_DIALOG => FileAction::DialogCard,
        TAG_MENU => FileAction::MenuRow,
        TAG_MENU_DISMISS => FileAction::MenuDismiss,
        TAG_FIELD => FileAction::Field,
        dialog::OK => FileAction::DialogOk,
        dialog::CANCEL => FileAction::DialogCancel,
        tag if (TAG_ROW_BASE..TAG_ROW_BASE + FILE_ROWS as u16).contains(&tag) => {
            FileAction::Row((tag - TAG_ROW_BASE) as u8)
        }
        tag if (TAG_DELETE_BASE..TAG_DELETE_BASE + FILE_ROWS as u16).contains(&tag) => {
            FileAction::Delete((tag - TAG_DELETE_BASE) as u8)
        }
        tag if (TAG_RENAME_BASE..TAG_RENAME_BASE + FILE_ROWS as u16).contains(&tag) => {
            FileAction::Rename((tag - TAG_RENAME_BASE) as u8)
        }
        _ => return None,
    })
}

pub fn error_msg(error: FileError) -> Msg {
    match error {
        FileError::Unavailable => Msg::FilesUnavailable,
        FileError::NoSuchFile => Msg::FilesNoSuch,
        FileError::AlreadyExists => Msg::FilesExists,
        FileError::NoSpace => Msg::FilesNoSpace,
        FileError::ReadOnly => Msg::FilesReadOnly,
        FileError::Unsupported => Msg::FilesUnsupported,
        FileError::Io => Msg::FilesIo,
        FileError::Busy => Msg::FilesBusy,
        FileError::InvalidPath => Msg::FilesInvalid,
        _ => Msg::FilesError,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilesPage;

impl Service for FilesPage {}

impl LocalPage for FilesPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        FilesRoot {
            snapshot: ctx.snapshot,
        }
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        if snapshot.pages.files.focused {
            TAG_FIELD
        } else {
            0
        }
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::When(files_moved))
    }
}

pub fn files_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.backed != next.backed
        || prev.pages != next.pages
        || prev.recording.playing != next.recording.playing
}

pub fn root(ctx: &PageContext<'_>) -> impl Children {
    FilesRoot {
        snapshot: ctx.snapshot,
    }
}

struct FilesRoot<'a> {
    snapshot: &'a FrameSnapshot,
}

impl Widget for FilesRoot<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let snapshot = self.snapshot;
        let lang = snapshot.lang;
        let theme = theme(snapshot);
        let t = move |msg: Msg| msg.bytes(lang);
        if !snapshot.backed.files {
            let unavailable = (
                Title(t(Msg::FilesTitle)),
                Divider::new().width(page::content_w(ui)),
                Caption::new(t(Msg::FilesUnavailable)),
            );
            return Widget::build(Body(unavailable), ui);
        }
        let w = snapshot.pages.files;
        if w.focused {
            let title = match w.dialog {
                FileDialog::Rename(_) => Msg::FilesRenameTitle,
                FileDialog::NewFolder => Msg::FilesNewTitle,
                _ => Msg::FilesTitle,
            };
            let hint = if w.invalid {
                t(Msg::FilesInvalid)
            } else {
                t(title)
            };
            let field = Fit(TextField::new(w.text.as_bytes())
                .tag(TAG_FIELD)
                .caret(w.text.cursor())
                .hint(hint)
                .invalid(w.invalid));
            return Widget::build(keyboard::Editor::new(field, w.text), ui);
        }
        let content = Body((
            Row::new(
                Style::new().width_len(FILL).middle(),
                Title(t(Msg::FilesTitle)),
            ),
            metadata_paint(w, lang, theme),
            FilesList {
                files: w,
                lang,
                theme,
            },
            toolbar(w, lang, theme),
        ));
        ui.column(Style::new().stretch().grow(1), |ui| {
            let _ = Widget::build(content, ui);
            let _ = Widget::build(confirm_dialog(w, lang), ui);
            let _ = Widget::build(context_menu(w, lang), ui);
        })
    }
}

struct Toolbar {
    w: FilesSnapshot,
    lang: Lang,
    theme: Theme,
}

impl Widget for Toolbar {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let t = move |msg: Msg| msg.bytes(self.lang);
        let w = self.w;
        let prev = State::NONE.then(State::DISABLED, !w.can_prev || w.busy);
        let next = State::NONE.then(State::DISABLED, !w.can_next || w.busy);
        let up = State::NONE.then(State::DISABLED, w.path.is_empty() || w.busy);
        let busy = State::NONE.then(State::DISABLED, w.busy);
        let surface = ui.color(self.theme.surface);
        ui.column(
            Style::new()
                .width_len(FILL)
                .height(TOOLBAR_H)
                .background(surface),
            |ui| {
                ui.row(
                    Style::new()
                        .width_len(FILL)
                        .height(TOOLBAR_H)
                        .gap(GAP)
                        .middle(),
                    |ui| {
                        ui.add(ToolbarButton {
                            label: t(Msg::FilesUp),
                            kind: ButtonKind::Text,
                            state: up,
                            width: TOOLBAR_UP_W,
                            tag: TAG_UP,
                            icon: ToolbarIcon::None,
                        });
                        ui.add(ToolbarButton {
                            label: t(Msg::FilesNewFolder),
                            kind: ButtonKind::Outlined,
                            state: busy,
                            width: TOOLBAR_NEW_W,
                            tag: TAG_NEW,
                            icon: ToolbarIcon::None,
                        });
                        ui.row(
                            Style::new()
                                .grow(1)
                                .basis(0)
                                .height(TOOLBAR_H)
                                .gap(2)
                                .middle(),
                            |ui| {
                                ui.add(ToolbarButton {
                                    label: b"<",
                                    kind: ButtonKind::Text,
                                    state: prev,
                                    width: TOOLBAR_PAGE_W,
                                    tag: TAG_PREV,
                                    icon: ToolbarIcon::None,
                                });
                                ui.add(page_indicator(w, self.lang));
                                ui.add(ToolbarButton {
                                    label: b">",
                                    kind: ButtonKind::Text,
                                    state: next,
                                    width: TOOLBAR_PAGE_W,
                                    tag: TAG_NEXT,
                                    icon: ToolbarIcon::None,
                                });
                            },
                        );
                        ui.add(ToolbarButton {
                            label: b"",
                            kind: ButtonKind::Text,
                            state: busy,
                            width: TOOLBAR_REFRESH_W,
                            tag: TAG_REFRESH,
                            icon: ToolbarIcon::Refresh,
                        });
                    },
                );
            },
        )
    }
}

fn toolbar(w: FilesSnapshot, lang: Lang, theme: Theme) -> impl Widget {
    Toolbar { w, lang, theme }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolbarIcon {
    None,
    Refresh,
}

#[derive(Clone, Copy, Debug)]
struct ToolbarButton {
    label: &'static [u8],
    kind: ButtonKind,
    state: State,
    width: i16,
    tag: u16,
    icon: ToolbarIcon,
}

impl Widget for ToolbarButton {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let style = Style::new()
            .width(self.width)
            .height(TOOLBAR_H)
            .tag(self.tag);
        paint(ui, style, move |canvas, rect, theme| {
            draw_toolbar_button(canvas, rect, self, theme);
        })
    }
}

fn draw_toolbar_button(canvas: &mut Canvas<'_>, rect: Rect, button: ToolbarButton, theme: &Theme) {
    let disabled = button.state.has(State::DISABLED);
    let active = button.state.has(State::PRESSED) || button.state.has(State::SELECTED);
    let face_h = 32.min(rect.h);
    let face = Rect::new(
        rect.x,
        rect.y + (rect.h - face_h).max(0) / 2,
        rect.w,
        face_h,
    );
    let ink = match button.kind {
        ButtonKind::Filled => {
            let paper = if disabled {
                theme.muted
            } else if active {
                theme.accent_pressed
            } else {
                theme.accent
            };
            canvas.set_color(Some(paper));
            canvas.fill_round_rect(face, CORNER);
            theme.on_accent
        }
        ButtonKind::Outlined => {
            if active {
                canvas.set_color(Some(theme.selection));
                canvas.fill_round_rect(face, CORNER);
            }
            let ink = if disabled { theme.muted } else { theme.accent };
            canvas.set_color(Some(ink));
            canvas.stroke_round_rect(face, CORNER);
            ink
        }
        ButtonKind::Text => {
            if active {
                canvas.set_color(Some(theme.selection));
                canvas.fill_round_rect(face, CORNER);
            }
            if disabled { theme.muted } else { theme.accent }
        }
    };
    canvas.set_color(Some(ink));
    match button.icon {
        ToolbarIcon::None => centre_text(canvas, button.label, face, ink),
        ToolbarIcon::Refresh => draw_refresh_icon(canvas, face),
    }
    canvas.set_color(None);
}

fn centre_text(canvas: &mut Canvas<'_>, text: &[u8], rect: Rect, color: crate::ui::Color) {
    let metrics = Metrics::default();
    let width = metrics.measure(text) as i32;
    let left = rect.x + (rect.w - width).max(0) / 2;
    let top = rect.y + (rect.h - metrics.height() as i32).max(0) / 2;
    canvas.set_color(Some(color));
    canvas.push_clip(rect);
    canvas.draw_text_at(text, left as isize, top.max(0) as usize, metrics);
    canvas.pop_clip();
}

fn draw_refresh_icon(canvas: &mut Canvas<'_>, rect: Rect) {
    let cx = rect.x + rect.w / 2;
    let cy = rect.y + rect.h / 2;
    let (left, top, right, bottom) = (cx - 6, cy - 6, cx + 6, cy + 6);
    for (x0, y0, x1, y1) in [
        (left, cy + 1, cx - 4, bottom - 2),
        (cx - 4, bottom - 2, cx + 3, bottom - 1),
        (cx + 3, bottom - 1, right - 1, cy + 2),
        (right - 1, cy + 2, right - 1, cy - 2),
        (right - 1, cy - 2, cx + 3, top + 1),
        (cx + 3, top + 1, cx - 2, top + 2),
        (cx - 2, top + 2, left + 1, cy - 2),
    ] {
        canvas.draw_line(x0 as isize, y0 as isize, x1 as isize, y1 as isize);
    }
    // Arrowhead at the upper-right end of the loop.
    canvas.draw_line(
        (right - 1) as isize,
        (cy - 2) as isize,
        (right - 4) as isize,
        (cy - 3) as isize,
    );
    canvas.draw_line(
        (right - 1) as isize,
        (cy - 2) as isize,
        (right - 2) as isize,
        (cy + 1) as isize,
    );
}

fn page_indicator(w: FilesSnapshot, lang: Lang) -> impl Widget {
    let _ = lang;
    let page = w.page.saturating_add(1).min(w.pages.max(1));
    let pages = w.pages.max(1);
    Paint::new(
        Style::new()
            .grow(1)
            .basis(0)
            .height(TOOLBAR_H)
            .tag(TAG_PAGE),
        move |canvas, rect, screen: PaintScreen| {
            let theme = Theme::of(screen.theme);
            let mut buf = [0u8; 11];
            let mut n = write_u16(page, &mut buf, 0);
            buf[n] = b'/';
            n += 1;
            n = write_u16(pages, &mut buf, n);
            let run: Fmt<11> = Fmt::from_run(&buf[..n]);
            let metrics = Metrics::default();
            let width = metrics.measure(&run) as i32;
            let left = rect.x + (rect.w - width).max(0) / 2;
            let top = rect.y + (rect.h - metrics.height() as i32).max(0) / 2;
            canvas.set_color(Some(theme.muted));
            canvas.push_clip(rect);
            canvas.draw_text_at(&run, left as isize, top.max(0) as usize, metrics);
            canvas.pop_clip();
            canvas.set_color(None);
        },
    )
}

fn context_menu(w: FilesSnapshot, lang: Lang) -> impl Widget {
    let t = move |msg: Msg| msg.bytes(lang);
    ContextMenu::new([t(Msg::FilesRename), t(Msg::FilesDelete)])
        .open(w.menu_row.is_some())
        .at(w.menu_x, w.menu_y)
        .tag(TAG_MENU)
        .dismiss(TAG_MENU_DISMISS)
}

fn confirm_dialog(w: FilesSnapshot, lang: Lang) -> impl Widget {
    let t = move |msg: Msg| msg.bytes(lang);
    let open = matches!(w.dialog, FileDialog::Delete(_));
    Dialog::new(
        t(Msg::FilesDeleteTitle),
        t(Msg::FilesDeleteBody),
        t(Msg::FilesDelete),
        t(Msg::Cancel),
    )
    .open(open)
    .tag(TAG_DIALOG)
}

fn metadata_paint(w: FilesSnapshot, lang: Lang, theme: Theme) -> impl Widget {
    Paint::new(
        Style::new().width_len(FILL).height(METRICS_H),
        move |canvas, rect, _screen| draw_metadata(canvas, rect, w, lang, theme),
    )
}

fn draw_metadata(canvas: &mut Canvas<'_>, rect: Rect, w: FilesSnapshot, lang: Lang, theme: Theme) {
    let top = (rect.y + (rect.h - LINE as i32).max(0) / 2).max(0) as usize;
    canvas.push_clip(rect);
    if let Some(error) = w.error {
        canvas.set_color(Some(theme.danger));
        canvas.draw_text(error_msg(error).bytes(lang), rect.x.max(0) as usize, top);
        canvas.pop_clip();
        return;
    }
    let mut right = rect.right() as isize;
    let mut left_limit = rect.x.max(0) as isize;
    if w.has_space {
        let free = format_size(w.space_free);
        let value_w = canvas.measure(&free) as isize;
        right -= value_w;
        canvas.set_color(Some(theme.muted));
        canvas.draw_text_right(&free, right, top);
        let label = Msg::FilesSpace.bytes(lang);
        let label_w = canvas.measure(label) as isize;
        right -= 4 + label_w;
        canvas.draw_text_right(label, right, top);
        right -= 4;
        left_limit = left_limit.max(right);
    }
    let path = if w.path.is_empty() {
        b"/".as_slice()
    } else {
        w.path.as_bytes()
    };
    if left_limit > rect.x.max(0) as isize + 1 {
        let clip = Rect::new(
            rect.x,
            rect.y,
            (left_limit - rect.x as isize).max(0) as i32,
            rect.h,
        );
        canvas.push_clip(clip);
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(path, rect.x.max(0) as usize, top);
        canvas.pop_clip();
    }
    canvas.pop_clip();
}

struct FilesList {
    files: FilesSnapshot,
    lang: Lang,
    theme: Theme,
}

impl Widget for FilesList {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let Self { files, lang, theme } = self;
        ui.column(Style::new().width_len(FILL).height(LIST_H), |ui| {
            if files.busy || files.error.is_some() || files.row_count == 0 {
                let (msg, color) = if files.busy {
                    (Msg::FilesBusy, theme.muted)
                } else if let Some(error) = files.error {
                    (error_msg(error), theme.danger)
                } else {
                    (Msg::FilesEmpty, theme.muted)
                };
                let status = Paint::new(
                    Style::new().width_len(FILL).height(LIST_H),
                    move |canvas, rect, _screen| {
                        draw_status(canvas, rect, msg.bytes(lang), color);
                    },
                );
                let _ = Widget::build(status, ui);
                return;
            }
            let count = usize::from(files.row_count.min(FILE_ROWS as u8));
            for (index, row) in files.rows.iter().take(count).enumerate() {
                let _ = build_file_row(ui, index as u8, *row, files, lang, theme);
            }
        })
    }
}

fn draw_status(canvas: &mut Canvas<'_>, rect: Rect, text: &[u8], color: crate::ui::Color) {
    canvas.push_clip(rect);
    canvas.set_color(Some(color));
    let width = canvas.measure(text) as i32;
    let left = (rect.x + (rect.w - width).max(0) / 2).max(0) as usize;
    let top = (rect.y + (rect.h - LINE as i32).max(0) / 2).max(0) as usize;
    canvas.draw_text(text, left, top);
    canvas.pop_clip();
}

/// Columns the row's trailing detail (DIR or size) occupies.
pub fn detail_width(is_dir: bool, size: u64) -> i32 {
    let metrics = Metrics::default();
    if is_dir {
        metrics.measure(b"DIR") as i32
    } else {
        metrics.measure(&format_size(size)) as i32
    }
}

/// Columns the name gets beside a row's detail. A revealed row translates the whole content
/// left and clips it; the text's own layout width does not shrink.
pub fn name_area_width(is_dir: bool, size: u64) -> i32 {
    let content_w = i32::from(ROW_W);
    (content_w - 2 * i32::from(ROW_PAD_X) - i32::from(GAP) - detail_width(is_dir, size)).max(0)
}

/// How many columns a row's name overflows its box.
pub fn name_overflow(name: &[u8], is_dir: bool, size: u64) -> i32 {
    let width = Metrics::at(NAME_FONT).measure(name) as i32;
    (width - name_area_width(is_dir, size)).max(0)
}

/// One full marquee cycle's span for `name`: its width plus the gap before it repeats.
pub fn marquee_span(name: &[u8]) -> u16 {
    (Metrics::at(NAME_FONT).measure(name) as u16)
        .saturating_add(MARQUEE_GAP as u16)
        .max(1)
}

/// Head bytes and tail-start byte kept when a run is middle-ellipsised into `width` columns.
/// The tail is the file extension whenever it can be made to fit beside the mark.
pub fn middle_fit(name: &[u8], width: i32, metrics: Metrics) -> (usize, usize, bool) {
    if metrics.measure(name) as i32 <= width {
        return (name.len(), name.len(), false);
    }
    let Ok(text) = core::str::from_utf8(name) else {
        return (0, name.len(), true);
    };
    let ellipsis = metrics.advance('…') as i32;
    let avail = (width - ellipsis).max(0);
    if avail <= 0 {
        return (0, name.len(), true);
    }
    let ext_at = text
        .rfind('.')
        .filter(|&idx| idx > 0 && idx + 1 < text.len())
        .unwrap_or(text.len());
    let tail_width = metrics.measure(&name[ext_at..]) as i32;
    let cell = metrics.advance('M') as i32;
    let tail_budget = if ext_at < text.len() {
        if tail_width <= (avail - cell).max(0) {
            tail_width
        } else {
            avail / 2
        }
    } else {
        0
    };
    let head_budget = (avail - tail_budget).max(0);
    let head_limit = if tail_budget > 0 { ext_at } else { text.len() };
    let mut head_end = 0;
    let mut used = 0;
    for (idx, ch) in text[..head_limit].char_indices() {
        let advance = metrics.advance(ch) as i32;
        if used + advance > head_budget {
            break;
        }
        used += advance;
        head_end = idx + ch.len_utf8();
    }
    let mut tail_start = text.len();
    if tail_budget > 0 {
        let mut used = 0;
        let mut start = text.len();
        for (idx, ch) in text[ext_at..].char_indices().rev() {
            let advance = metrics.advance(ch) as i32;
            if used + advance > tail_budget {
                break;
            }
            used += advance;
            start = ext_at + idx;
        }
        tail_start = start;
    }
    (head_end, tail_start, true)
}

fn draw_middle_name(
    canvas: &mut Canvas<'_>,
    name: &[u8],
    rect: Rect,
    top: usize,
    metrics: Metrics,
) {
    let (head, tail, truncated) = middle_fit(name, rect.w, metrics);
    if !truncated {
        canvas.draw_text_at(name, rect.x as isize, top, metrics);
        return;
    }
    let mut pen = rect.x as isize;
    if let Ok(text) = core::str::from_utf8(&name[..head]) {
        for ch in text.chars() {
            canvas.draw_char_at(ch, pen, top, metrics);
            pen += metrics.advance(ch) as isize;
        }
    }
    canvas.draw_char_at('…', pen, top, metrics);
    pen += metrics.advance('…') as isize;
    if let Ok(text) = core::str::from_utf8(&name[tail..]) {
        for ch in text.chars() {
            canvas.draw_char_at(ch, pen, top, metrics);
            pen += metrics.advance(ch) as isize;
        }
    }
}

fn draw_action_cell(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    label: &[u8],
    paper: crate::ui::Color,
    ink: crate::ui::Color,
) {
    canvas.set_color(Some(paper));
    canvas.fill_rect(rect);
    canvas.set_color(Some(ink));
    let width = Metrics::default().measure(label) as i32;
    let left = (rect.x + (rect.w - width).max(0) / 2).max(0) as usize;
    let top = (rect.y + (rect.h - Metrics::default().height() as i32).max(0) / 2).max(0) as usize;
    canvas.push_clip(rect);
    canvas.draw_text(label, left, top);
    canvas.pop_clip();
}

fn draw_action_strip(canvas: &mut Canvas<'_>, rect: Rect, lang: Lang, theme: &Theme) {
    let rename = Msg::FilesRename.bytes(lang);
    let delete = Msg::FilesDelete.bytes(lang);
    if rect.w >= i32::from(ACTIONS_W) {
        let rename_rect = Rect::new(rect.x, rect.y, i32::from(ACTION_W), rect.h);
        let delete_rect = Rect::new(
            rect.x + i32::from(ACTION_W),
            rect.y,
            i32::from(ACTION_W),
            rect.h,
        );
        draw_action_cell(canvas, rename_rect, rename, theme.accent, theme.on_accent);
        draw_action_cell(canvas, delete_rect, delete, theme.danger, theme.on_accent);
        return;
    }
    // A partial strip shows the rightmost edge of the full action band, clipped to the gap.
    canvas.push_clip(rect);
    let full_x = rect.right() - i32::from(ACTIONS_W);
    draw_action_cell(
        canvas,
        Rect::new(full_x, rect.y, i32::from(ACTION_W), rect.h),
        rename,
        theme.accent,
        theme.on_accent,
    );
    draw_action_cell(
        canvas,
        Rect::new(
            full_x + i32::from(ACTION_W),
            rect.y,
            i32::from(ACTION_W),
            rect.h,
        ),
        delete,
        theme.danger,
        theme.on_accent,
    );
    canvas.pop_clip();
}

fn draw_row_content(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    index: u8,
    files: FilesSnapshot,
    row: FileRow,
    reveal: i16,
    theme: &Theme,
) {
    let reveal = reveal.clamp(0, ACTIONS_W);
    let full_left = rect.x - i32::from(reveal);
    let name_metrics = Metrics::at(NAME_FONT);
    let detail_metrics = Metrics::default();
    let area_w = name_area_width(row.is_dir, row.size);
    let name_rect = Rect::new(full_left + i32::from(ROW_PAD_X), rect.y, area_w, rect.h);
    let name_top = (rect.y + (rect.h - name_metrics.height() as i32).max(0) / 2).max(0) as usize;
    let name_color = if row.playing {
        theme.playing
    } else {
        theme.foreground
    };
    canvas.push_clip(rect);
    canvas.set_color(Some(name_color));
    if area_w > 0 {
        let active = files.row_open.or(files.menu_row) == Some(index);
        let overflow = name_overflow(row.name(), row.is_dir, row.size);
        canvas.push_clip(name_rect);
        if files.marquee && active && overflow > 0 {
            let span = i32::from(marquee_span(row.name()));
            let shift = i32::from(files.marquee_offset) % span;
            let top = name_top;
            for copy in 0..2 {
                let mut pen = name_rect.x as isize - shift as isize + copy * span as isize;
                for ch in Chars::new(row.name()) {
                    canvas.draw_char_at(ch, pen, top, name_metrics);
                    pen += name_metrics.advance(ch) as isize;
                }
            }
        } else {
            draw_middle_name(canvas, row.name(), name_rect, name_top, name_metrics);
        }
        canvas.pop_clip();
    }
    let (detail, detail_color) = if row.is_dir {
        (Fmt::from_run(b"DIR"), theme.accent)
    } else {
        (format_size(row.size), theme.muted)
    };
    let detail_right = rect.right() - i32::from(ROW_PAD_X);
    let detail_left = detail_right - detail_metrics.measure(&detail) as i32;
    let detail_top =
        (rect.y + (rect.h - detail_metrics.height() as i32).max(0) / 2).max(0) as usize;
    canvas.set_color(Some(detail_color));
    canvas.push_clip(rect);
    canvas.draw_text_at(&detail, detail_left as isize, detail_top, detail_metrics);
    canvas.pop_clip();
    canvas.pop_clip();
    canvas.set_color(None);
}

fn build_file_row(
    ui: &mut Ui<'_, '_>,
    index: u8,
    row: FileRow,
    files: FilesSnapshot,
    lang: Lang,
    _theme: Theme,
) -> NodeId {
    let open = files.row_open == Some(index);
    let reveal = if open {
        files.row_reveal.clamp(0, ACTIONS_W)
    } else {
        0
    };
    ui.row(Style::new().width_len(FILL).height(ROW_H), |ui| {
        let content_style = Style::new()
            .grow(1)
            .basis(0)
            .height(ROW_H)
            .tag(row_tag(index));
        let _ = paint(ui, content_style, move |canvas, rect, theme| {
            draw_row_content(canvas, rect, index, files, row, reveal, theme);
        });
        if reveal >= ACTIONS_W {
            let rename_style = Style::new()
                .width(ACTION_W)
                .height(ROW_H)
                .tag(rename_tag(index));
            let rename_label = Msg::FilesRename.bytes(lang);
            let _ = paint(ui, rename_style, move |canvas, rect, theme| {
                draw_action_cell(canvas, rect, rename_label, theme.accent, theme.on_accent);
            });
            let delete_style = Style::new()
                .width(ACTION_W)
                .height(ROW_H)
                .tag(delete_tag(index));
            let delete_label = Msg::FilesDelete.bytes(lang);
            let _ = paint(ui, delete_style, move |canvas, rect, theme| {
                draw_action_cell(canvas, rect, delete_label, theme.danger, theme.on_accent);
            });
        } else if reveal > 0 {
            let strip_style = Style::new().width(reveal).height(ROW_H);
            let _ = paint(ui, strip_style, move |canvas, rect, theme| {
                draw_action_strip(canvas, rect, lang, theme);
            });
        }
    })
}

/// A byte count in the shortest unit that keeps its magnitude readable.
pub fn format_size(size: u64) -> crate::ui::text::Fmt<12> {
    const UNITS: [u8; 4] = *b"BKMG";
    let mut buf = [0u8; 12];
    if size < 1024 {
        let n = crate::ui::text::write_u64(size, &mut buf, 0);
        buf[n] = b'B';
        return crate::ui::text::Fmt::from_run(&buf[..n + 1]);
    }
    let mut unit = 0usize;
    let mut divisor = 1u64;
    while unit + 1 < UNITS.len() && size / divisor >= 1024 {
        divisor = divisor.saturating_mul(1024);
        unit += 1;
    }
    let whole = size / divisor;
    let frac = ((size % divisor) * 10) / divisor;
    let mut n = crate::ui::text::write_u64(whole, &mut buf, 0);
    if frac > 0 && n + 2 < buf.len() {
        buf[n] = b'.';
        n += 1;
        buf[n] = b'0' + frac as u8;
        n += 1;
    }
    buf[n] = UNITS[unit.min(UNITS.len() - 1)];
    n += 1;
    crate::ui::text::Fmt::from_run(&buf[..n])
}
