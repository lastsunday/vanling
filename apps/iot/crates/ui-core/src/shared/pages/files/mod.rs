//! The Files page: the device's file browser, its compact row controls and its two-step edits.

use crate::ui::panel::{LINE, TOUCH_MIN};
use crate::ui::{Canvas, Children, Length, NodeId, Rect, Row, Style, Ui, Widget};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::model::{FILE_ROWS, FileError};
use crate::shared::page::{self, Body, Caption, FILL, Fit, Title, theme};
use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, Service};
use crate::shared::snapshot::{FileDialog, FileRow, FilesSnapshot, FrameSnapshot, PageContext};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::keyboard;
use crate::shared::ui::widgets::{Button, Dialog, Divider, Paint, TextField, dialog};

pub const ROW_H: i16 = TOUCH_MIN as i16;
pub const ACTION_W: i16 = 56;
pub const METRICS_H: i16 = LINE as i16;
pub const LIST_H: i16 = ROW_H * FILE_ROWS as i16;
pub const GAP: i16 = 4;
pub const TOOLBAR_BUTTON_W: i16 = (page::CONTENT_W - 4 * GAP) / 5;

/// Toolbar and field tags. Rows and their actions live in disjoint ranges so a row's tag
/// never collides with another row's control.
pub const TAG_REFRESH: u16 = 1;
pub const TAG_UP: u16 = 2;
pub const TAG_NEW: u16 = 3;
pub const TAG_PREV: u16 = 4;
pub const TAG_NEXT: u16 = 5;
pub const TAG_DIALOG: u16 = 6;
pub const TAG_FIELD: u16 = 7;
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
            let editor = (
                Caption::new(t(title)),
                Fit(TextField::new(w.text.as_bytes())
                    .tag(TAG_FIELD)
                    .caret(w.text.cursor())),
                Fit(keyboard::Keyboard::new(w.text).z(10).docked()),
                w.invalid.then(|| Caption::new(t(Msg::FilesInvalid))),
            );
            return Widget::build(Body(editor), ui);
        }
        let body = Body((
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
            toolbar(w, lang),
            confirm_dialog(w, lang),
        ));
        Widget::build(body, ui)
    }
}

fn toolbar(w: FilesSnapshot, lang: Lang) -> impl Widget {
    let t = move |msg: Msg| msg.bytes(lang);
    let prev = State::NONE.then(State::DISABLED, !w.can_prev || w.busy);
    let next = State::NONE.then(State::DISABLED, !w.can_next || w.busy);
    let up = State::NONE.then(State::DISABLED, w.path.is_empty() || w.busy);
    let busy = State::NONE.then(State::DISABLED, w.busy);
    Row::new(
        Style::new().width_len(FILL).gap(GAP),
        (
            Button::new(t(Msg::FilesUp))
                .kind(ButtonKind::Outlined)
                .state(up)
                .width(TOOLBAR_BUTTON_W)
                .visual_height(ROW_H)
                .tag(TAG_UP),
            Button::new(t(Msg::FilesNewFolder))
                .kind(ButtonKind::Outlined)
                .state(busy)
                .width(TOOLBAR_BUTTON_W)
                .visual_height(ROW_H)
                .tag(TAG_NEW),
            Button::new(t(Msg::FilesPrev))
                .kind(ButtonKind::Outlined)
                .state(prev)
                .width(TOOLBAR_BUTTON_W)
                .visual_height(ROW_H)
                .tag(TAG_PREV),
            Button::new(t(Msg::FilesNext))
                .kind(ButtonKind::Outlined)
                .state(next)
                .width(TOOLBAR_BUTTON_W)
                .visual_height(ROW_H)
                .tag(TAG_NEXT),
            Button::new(t(Msg::Refresh))
                .kind(ButtonKind::Outlined)
                .state(busy)
                .width(TOOLBAR_BUTTON_W)
                .visual_height(ROW_H)
                .tag(TAG_REFRESH),
        ),
    )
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
                let _ = build_file_row(ui, index as u8, *row, lang, theme);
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

fn build_file_row(
    ui: &mut Ui<'_, '_>,
    index: u8,
    row: FileRow,
    lang: Lang,
    theme: Theme,
) -> NodeId {
    let t = move |msg: Msg| msg.bytes(lang);
    let fg = ui.color(theme.foreground);
    let playing = ui.color(theme.playing);
    let accent = ui.color(theme.accent);
    let muted = ui.color(theme.muted);
    ui.row(Style::new().width_len(FILL).height(ROW_H).gap(GAP), |ui| {
        ui.row(
            Style::new()
                .grow(1)
                .basis(0)
                .height(ROW_H)
                .middle()
                .gap(GAP)
                .tag(row_tag(index)),
            |ui| {
                let name_color = if row.playing { playing } else { fg };
                ui.text(
                    row.name(),
                    Style::new()
                        .grow(1)
                        .ellipsis()
                        .color(name_color)
                        .font_size(Length::Px(16)),
                );
                if row.is_dir {
                    ui.text(b"DIR", Style::new().color(accent));
                } else {
                    let info = format_size(row.size);
                    ui.text(&info, Style::new().color(muted));
                }
            },
        );
        for (tag, label) in [
            (rename_tag(index), t(Msg::FilesRename)),
            (delete_tag(index), t(Msg::FilesDelete)),
        ] {
            let _ = Widget::build(
                Button::new(label)
                    .kind(ButtonKind::Outlined)
                    .width(ACTION_W)
                    .visual_height(ROW_H)
                    .tag(tag),
                ui,
            );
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
