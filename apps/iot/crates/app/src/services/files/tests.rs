use super::*;
use crate::services::{LocalPage, Service, Services, descriptor};
use crate::shared::intent::{BusinessIntent, FileIntent, GestureIntent, InputIntent, Key};
use crate::shared::model::{
    Backed, DeviceState, FileCommand, FileError, FilePath, RecordingCommand, RecordingSummary,
};
use crate::shared::pages::files::{
    self, ACTION_W, ACTIONS_W, TAG_FIELD, TAG_MENU, TAG_MENU_DISMISS, TAG_NEW, TAG_NEXT, TAG_PAGE,
    TAG_PREV, TAG_REFRESH, TAG_UP, delete_tag, format_size, middle_fit, name_overflow, rename_tag,
    row_tag,
};
use crate::shared::route::{Navigator, PageId};
use crate::shared::snapshot::{FileDialog, FilesSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::widgets::keyboard;
use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use iot_core::ui::font::Metrics;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS, TOUCH_MIN};
use iot_core::ui::{Layout, Rect};

fn state(files: bool) -> DeviceState {
    DeviceState {
        nav: Navigator::new(PageId::Files),
        backed: Backed {
            files,
            recording: true,
            playback: true,
            audio: true,
            ..Backed::NONE
        },
        ..DeviceState::default()
    }
}

fn row(name: &str, is_dir: bool, size: u64, playable: bool) -> FilesRow {
    let mut row = FilesRow::default();
    row.set_name(name);
    row.is_dir = is_dir;
    row.size = size;
    row.playable = playable;
    row
}

fn listing(path: &str, rows: &[FilesRow], cursor: u16, total: u16) -> FilesPageListing {
    let mut listing = FilesPageListing {
        path: FilePath::parse(path).expect("valid fixture path"),
        cursor,
        total,
        has_space: true,
        space_total: 4 * 1024 * 1024,
        space_free: 3 * 1024 * 1024,
        ..FilesPageListing::default()
    };
    listing.row_count = rows.len().min(FILE_ROWS) as u8;
    for (out, row) in listing.rows.iter_mut().zip(rows.iter()) {
        *out = *row;
    }
    listing
}

fn publish(files: &FilesService) -> FilesSnapshot {
    let mut pages = PageSnapshot::default();
    files.publish(&mut pages);
    pages.files
}

fn tap_in(page: &mut FilesService, state: &DeviceState, tag: u16) -> Option<BusinessIntent> {
    let rect = crate::services::testkit::layout(page, PageId::Files)
        .rect(tag)
        .unwrap_or_default();
    page.handle_event(
        GestureIntent::Tap {
            id: 0,
            tag,
            value: 0,
            rect,
        },
        state,
    )
}

fn key(page: &mut FilesService, state: &DeviceState, key: Key) -> Option<BusinessIntent> {
    page.handle_event(
        GestureIntent::Key {
            tag: keyboard::TAG,
            key,
            at_ms: 0,
        },
        state,
    )
}

fn apply(files: &mut FilesService, state: &mut DeviceState, intent: FileIntent) -> Option<Command> {
    files.apply(&BusinessIntent::Files(intent), state).0
}

fn name_of(name: &str) -> ([u8; FILE_NAME_BYTES], u8) {
    let mut bytes = [0u8; FILE_NAME_BYTES];
    let len = name.len().min(FILE_NAME_BYTES);
    bytes[..len].copy_from_slice(&name.as_bytes()[..len]);
    (bytes, len as u8)
}

#[test]
fn files_are_unavailable_until_the_board_backs_them() {
    let mut state = state(false);
    let mut files = FilesService::default();
    assert_eq!(apply(&mut files, &mut state, FileIntent::Refresh), None);
    assert_eq!(tap_in(&mut files, &state, TAG_NEW), None);
    assert_eq!(tap_in(&mut files, &state, TAG_REFRESH), None);
    let w = publish(&files);
    assert!(!w.focused);
    assert_eq!(w.dialog, FileDialog::None);
}

#[test]
fn refresh_and_folders_walk_the_tree_and_up_stops_at_root() {
    let mut state = state(true);
    let mut files = FilesService::default();
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Refresh),
        Some(Command::Files(FileCommand::List {
            path: FilePath::default(),
            cursor: 0,
        }))
    );
    assert!(publish(&files).busy);
    files.apply_listing(listing(
        "",
        &[
            row("recordings", true, 0, false),
            row("note.txt", false, 12, false),
        ],
        0,
        2,
    ));
    let w = publish(&files);
    assert!(w.loaded);
    assert!(!w.busy);
    assert_eq!(w.row_count, 2);
    assert_eq!(w.rows[0].name(), b"recordings");
    assert!(w.rows[0].is_dir);
    assert_eq!(w.rows[1].size, 12);
    assert!(w.has_space);

    let enter = tap_in(&mut files, &state, row_tag(0));
    assert_eq!(enter, Some(BusinessIntent::Files(FileIntent::Enter(0))));
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Enter(0)),
        Some(Command::Files(FileCommand::List {
            path: FilePath::parse("recordings").unwrap(),
            cursor: 0,
        }))
    );
    files.apply_listing(listing(
        "recordings",
        &[row("recording-0.vlr", false, 64, true)],
        0,
        1,
    ));
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Up),
        Some(Command::Files(FileCommand::List {
            path: FilePath::default(),
            cursor: 0,
        }))
    );
    files.apply_listing(listing("", &[], 0, 0));
    assert_eq!(apply(&mut files, &mut state, FileIntent::Up), None);
    assert_eq!(apply(&mut files, &mut state, FileIntent::Enter(0)), None);
}

#[test]
fn pagination_turns_only_when_the_page_exists() {
    let mut state = state(true);
    let mut files = FilesService::default();
    let rows: Vec<FilesRow> = (0..6)
        .map(|index| row(&format!("f{index}.txt"), false, index, false))
        .collect();
    files.apply_listing(listing("", &rows, 0, 10));
    let w = publish(&files);
    assert_eq!(w.page, 0);
    assert_eq!(w.pages, 4);
    assert!(!w.can_prev);
    assert!(w.can_next);

    assert_eq!(
        tap_in(&mut files, &state, crate::shared::pages::files::TAG_NEXT),
        Some(BusinessIntent::Files(FileIntent::NextPage))
    );
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::NextPage),
        Some(Command::Files(FileCommand::List {
            path: FilePath::default(),
            cursor: 3,
        }))
    );
    let rest = listing("", &[row("g.txt", false, 1, false)], 3, 4);
    files.apply_listing(rest);
    let w = publish(&files);
    assert_eq!(w.page, 1);
    assert!(w.can_prev);
    assert!(!w.can_next);
    assert_eq!(apply(&mut files, &mut state, FileIntent::NextPage), None);
    assert_eq!(
        tap_in(&mut files, &state, TAG_PREV),
        Some(BusinessIntent::Files(FileIntent::PrevPage))
    );
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::PrevPage),
        Some(Command::Files(FileCommand::List {
            path: FilePath::default(),
            cursor: 0,
        }))
    );
    files.apply_listing(listing("", &[], 0, 0));
    assert_eq!(apply(&mut files, &mut state, FileIntent::PrevPage), None);
}

#[test]
fn delete_asks_first_then_emits_the_visible_path() {
    let mut state = state(true);
    let mut files = FilesService::default();
    files.apply_listing(listing("", &[row("note.txt", false, 12, false)], 0, 1));
    assert_eq!(tap_in(&mut files, &state, delete_tag(0)), None);
    assert_eq!(publish(&files).dialog, FileDialog::Delete(0));
    assert_eq!(
        tap_in(
            &mut files,
            &state,
            crate::shared::ui::widgets::dialog::CANCEL
        ),
        None
    );
    assert_eq!(publish(&files).dialog, FileDialog::None);
    assert_eq!(tap_in(&mut files, &state, delete_tag(0)), None);
    assert_eq!(
        tap_in(&mut files, &state, crate::shared::ui::widgets::dialog::OK),
        Some(BusinessIntent::Files(FileIntent::Delete(0)))
    );
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Delete(0)),
        Some(Command::Files(FileCommand::Delete {
            path: FilePath::parse("note.txt").unwrap(),
        }))
    );
    let w = publish(&files);
    assert!(w.busy);
    assert_eq!(w.dialog, FileDialog::None);
}

#[test]
fn active_log_delete_reports_busy_and_keeps_the_rows() {
    let mut state = state(true);
    let mut files = FilesService::default();
    files.apply_listing(listing(
        "logs",
        &[row("system-20260101.log", false, 99, false)],
        0,
        1,
    ));
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Delete(0)),
        Some(Command::Files(FileCommand::Delete {
            path: FilePath::parse("logs/system-20260101.log").unwrap(),
        }))
    );
    files.apply_failure(FilesFailure::Operation(FileError::Busy));
    let w = publish(&files);
    assert!(!w.busy);
    assert_eq!(w.error, Some(FileError::Busy));
    assert_eq!(w.row_count, 1);
    assert_eq!(w.rows[0].name(), b"system-20260101.log");
}

#[test]
fn recording_delete_goes_through_the_recording_channel() {
    let mut state = state(true);
    state.recording.set_summaries(&[RecordingSummary {
        id: 0,
        ms: 100,
        bytes: 64,
    }]);
    let mut files = FilesService::default();
    files.apply_listing(listing(
        "recordings",
        &[row("recording-0.vlr", false, 64, true)],
        0,
        1,
    ));
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Delete(0)),
        Some(Command::Recording(RecordingCommand::Delete(0)))
    );
    assert!(!state.recording.contains(0));
    assert!(publish(&files).busy);
}

#[test]
fn play_and_stop_toggle_from_a_playable_row_and_sync_the_highlight() {
    let mut state = state(true);
    state.recording.set_summaries(&[RecordingSummary {
        id: 0,
        ms: 100,
        bytes: 64,
    }]);
    let mut files = FilesService::default();
    files.apply_listing(listing(
        "recordings",
        &[row("recording-0.vlr", false, 64, true)],
        0,
        1,
    ));
    assert_eq!(
        tap_in(&mut files, &state, row_tag(0)),
        Some(BusinessIntent::Files(FileIntent::Enter(0)))
    );
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Enter(0)),
        Some(Command::Recording(RecordingCommand::Play(0)))
    );
    assert_eq!(state.recording.playing, Some(0));
    let w = publish(&files);
    assert!(w.rows[0].playing);
    assert_eq!(w.playing, Some(0));

    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Enter(0)),
        Some(Command::Recording(RecordingCommand::StopPlay))
    );
    assert_eq!(state.recording.playing, None);
    assert!(!publish(&files).rows[0].playing);

    state.recording.playing = Some(0);
    files.sync_playing(None);
    assert!(!publish(&files).rows[0].playing);
    files.sync_playing(Some(0));
    assert!(publish(&files).rows[0].playing);

    state.recording.set_summaries(&[]);
    state.recording.playing = None;
    assert_eq!(apply(&mut files, &mut state, FileIntent::Enter(0)), None);
    state.backed.recording = false;
    assert_eq!(apply(&mut files, &mut state, FileIntent::Enter(0)), None);
    files.apply_listing(listing("", &[row("plain.bin", false, 1, false)], 0, 1));
    assert_eq!(apply(&mut files, &mut state, FileIntent::Enter(0)), None);
}

#[test]
fn taps_dispatch_known_media_extensions_to_the_media_intents() {
    let mut state = state(true);
    let mut files = FilesService::default();
    files.apply_listing(listing(
        "mix",
        &[
            row("Song.MP3", false, 10, true),
            row("clip.mjpeg", false, 10, true),
            row("notes.TXT", false, 10, true),
        ],
        0,
        3,
    ));
    assert_eq!(
        tap_in(&mut files, &state, row_tag(0)),
        Some(BusinessIntent::Media(
            crate::shared::intent::MediaIntent::PlayMusic(FilePath::parse("mix/Song.MP3").unwrap())
        ))
    );
    assert_eq!(
        tap_in(&mut files, &state, row_tag(1)),
        Some(BusinessIntent::Media(
            crate::shared::intent::MediaIntent::PlayVideo(
                FilePath::parse("mix/clip.mjpeg").unwrap()
            )
        ))
    );
    assert_eq!(
        tap_in(&mut files, &state, row_tag(2)),
        Some(BusinessIntent::Media(
            crate::shared::intent::MediaIntent::OpenText(FilePath::parse("mix/notes.TXT").unwrap())
        ))
    );
    files.apply_listing(listing("mix", &[row("readme.bin", false, 10, false)], 0, 1));
    assert_eq!(
        tap_in(&mut files, &state, row_tag(0)),
        None,
        "unknown extensions keep no action"
    );
    files.apply_listing(listing("mix", &[row("Song.MP3", false, 10, true)], 0, 1));

    // Direct Enter from a non-touch caller takes the same media path.
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Enter(0)),
        Some(Command::Media(crate::shared::model::MediaCommand::Open {
            kind: crate::shared::model::LocalMediaKind::Music,
            path: FilePath::parse("mix/Song.MP3").unwrap(),
            generation: 1,
        }))
    );
    state.backed.files = false;
    assert_eq!(
        tap_in(&mut files, &state, row_tag(0)),
        None,
        "a board without files has no media tap to dispatch"
    );
}

#[test]
fn local_media_marks_its_row_and_delete_or_rename_is_busy_after_returning() {
    use crate::shared::intent::MediaIntent;
    use crate::shared::model::{LocalMediaKind, MediaCommand};
    let mut state = state(true);
    let mut files = FilesService::default();
    let track = FilePath::parse("music/loop.flac").unwrap();
    files.apply_listing(listing(
        "music",
        &[row("loop.flac", false, 100, true)],
        0,
        1,
    ));
    let mut media = crate::services::media::MediaService;
    assert_eq!(
        media
            .apply(
                &BusinessIntent::Media(MediaIntent::PlayMusic(track)),
                &mut state
            )
            .0,
        Some(Command::Media(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: track,
            generation: 1,
        }))
    );
    files.sync_media(Some(track));
    let w = publish(&files);
    assert!(w.rows[0].playing);
    assert_eq!(w.playing, None, "recording playback latch stays empty");

    // Leaving and coming back keeps the row marked from the same state.
    files.on_leave();
    files.on_enter();
    files.apply_listing(listing(
        "music",
        &[row("loop.flac", false, 100, true)],
        0,
        1,
    ));
    files.sync_media(Some(track));
    assert!(publish(&files).rows[0].playing);

    // The file, and a directory containing it, are refused before the store sees a command.
    assert_eq!(tap_in(&mut files, &state, delete_tag(0)), None);
    assert_eq!(
        tap_in(&mut files, &state, crate::shared::ui::widgets::dialog::OK),
        Some(BusinessIntent::Files(FileIntent::Delete(0)))
    );
    assert_eq!(apply(&mut files, &mut state, FileIntent::Delete(0)), None);
    let w = publish(&files);
    assert_eq!(w.error, Some(FileError::Busy));
    assert_eq!(w.dialog, FileDialog::None);
    assert!(!w.busy);

    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::Rename {
                index: 0,
                name: name_of("moved.flac").0,
                len: 10,
            }
        ),
        None
    );
    assert_eq!(publish(&files).error, Some(FileError::Busy));

    state.local_media.path = FilePath::parse("music").unwrap();
    assert!(state.local_media.protects_path("music/loop.flac"));
    state.local_media.stop();
    assert_eq!(
        apply(&mut files, &mut state, FileIntent::Delete(0)),
        Some(Command::Files(FileCommand::Delete { path: track }))
    );
}

#[test]
fn an_open_text_marks_its_row_and_refuses_delete_or_rename_as_busy() {
    use crate::shared::intent::MediaIntent;
    use crate::shared::model::{LocalMediaKind, MediaCommand};
    let mut state = state(true);
    let mut files = FilesService::default();
    let note = FilePath::parse("notes/readme.txt").unwrap();
    files.apply_listing(listing(
        "notes",
        &[row("readme.txt", false, 12, true)],
        0,
        1,
    ));
    let mut media = crate::services::media::MediaService;
    assert_eq!(
        media
            .apply(
                &BusinessIntent::Media(MediaIntent::OpenText(note)),
                &mut state
            )
            .0,
        Some(Command::Media(MediaCommand::Open {
            kind: LocalMediaKind::Text,
            path: note,
            generation: 1,
        }))
    );
    files.sync_media(Some(note));
    assert!(publish(&files).rows[0].playing);

    assert_eq!(apply(&mut files, &mut state, FileIntent::Delete(0)), None);
    assert_eq!(publish(&files).error, Some(FileError::Busy));
    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::Rename {
                index: 0,
                name: name_of("renamed.txt").0,
                len: 11,
            }
        ),
        None
    );
    assert_eq!(publish(&files).error, Some(FileError::Busy));
}

#[test]
fn new_folder_types_cancels_and_validates_the_name() {
    let state = state(true);
    let mut files = FilesService::default();
    files.apply_listing(listing("", &[], 0, 0));
    assert_eq!(tap_in(&mut files, &state, TAG_NEW), None);
    let w = publish(&files);
    assert!(w.focused);
    assert_eq!(w.dialog, FileDialog::NewFolder);
    assert!(tap_in(&mut files, &state, TAG_FIELD).is_none());
    assert!(w.focused);
    assert_eq!(key(&mut files, &state, Key::Cancel), None);
    assert!(!publish(&files).focused);

    assert_eq!(tap_in(&mut files, &state, TAG_NEW), None);
    for byte in b"new" {
        assert_eq!(key(&mut files, &state, Key::Char(*byte)), None);
    }
    assert_eq!(publish(&files).text.as_bytes(), b"new");
    assert_eq!(
        key(&mut files, &state, Key::Cancel),
        Some(BusinessIntent::Files(FileIntent::NewFolder {
            name: name_of("new").0,
            len: 3,
        }))
    );
    assert!(!publish(&files).focused);
    let mut state = state;
    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::NewFolder {
                name: name_of("new").0,
                len: 3,
            },
        ),
        Some(Command::Files(FileCommand::Mkdir {
            path: FilePath::parse("new").unwrap(),
        }))
    );

    files.apply_listing(listing("", &[], 0, 0));
    assert_eq!(tap_in(&mut files, &state, TAG_NEW), None);
    assert_eq!(key(&mut files, &state, Key::Char(b'/')), None);
    assert_eq!(key(&mut files, &state, Key::Cancel), None);
    let w = publish(&files);
    assert!(w.focused);
    assert!(w.invalid);
    assert_eq!(w.dialog, FileDialog::NewFolder);
    assert_eq!(key(&mut files, &state, Key::Backspace), None);
    assert!(!publish(&files).invalid);
    assert_eq!(key(&mut files, &state, Key::Char(b'x')), None);
    assert_eq!(
        key(&mut files, &state, Key::Cancel),
        Some(BusinessIntent::Files(FileIntent::NewFolder {
            name: name_of("x").0,
            len: 1,
        }))
    );

    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::NewFolder {
                name: name_of("../bad").0,
                len: 6,
            },
        ),
        None
    );
    let w = publish(&files);
    assert!(!w.busy);
    assert_eq!(w.error, Some(FileError::InvalidPath));
}

#[test]
fn rename_seeds_the_row_and_cancel_with_selection_only_edits() {
    let mut state = state(true);
    let mut files = FilesService::default();
    files.apply_listing(listing("", &[row("a.txt", false, 8, false)], 0, 1));
    assert_eq!(tap_in(&mut files, &state, rename_tag(0)), None);
    let w = publish(&files);
    assert!(w.focused);
    assert_eq!(w.dialog, FileDialog::Rename(0));
    assert_eq!(w.text.as_bytes(), b"a.txt");

    let rect = crate::services::testkit::layout(&files, PageId::Files)
        .rect(TAG_FIELD)
        .unwrap_or(Rect::new(0, 0, 200, 24));
    assert_eq!(
        files.handle_event(
            GestureIntent::Hold {
                id: 0,
                tag: TAG_FIELD,
                x: 1,
                y: 1,
                rect,
            },
            &state
        ),
        None
    );
    assert_eq!(key(&mut files, &state, Key::Cancel), None);
    assert!(publish(&files).focused);
    assert!(publish(&files).text.selection().is_none());
    assert_eq!(
        key(&mut files, &state, Key::Cancel),
        Some(BusinessIntent::Files(FileIntent::Rename {
            index: 0,
            name: name_of("a.txt").0,
            len: 5,
        }))
    );
    assert!(!publish(&files).focused);
    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::Rename {
                index: 0,
                name: name_of("a.txt").0,
                len: 5,
            },
        ),
        None
    );
    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::Rename {
                index: 0,
                name: name_of("b.txt").0,
                len: 5,
            },
        ),
        Some(Command::Files(FileCommand::Rename {
            from: FilePath::parse("a.txt").unwrap(),
            to: FilePath::parse("b.txt").unwrap(),
        }))
    );
    assert_eq!(
        apply(
            &mut files,
            &mut state,
            FileIntent::Rename {
                index: 0,
                name: name_of(".").0,
                len: 1,
            },
        ),
        None
    );
    assert_eq!(publish(&files).error, Some(FileError::InvalidPath));
}

#[test]
fn failures_clear_busy_and_listing_errors_mark_loaded() {
    let mut files = FilesService::default();
    files.apply_listing(listing("", &[row("a", false, 1, false)], 0, 1));
    files.apply_failure(FilesFailure::Listing(FileError::Unavailable));
    let w = publish(&files);
    assert!(w.loaded);
    assert!(!w.busy);
    assert_eq!(w.error, Some(FileError::Unavailable));

    files.apply_listing(listing("", &[row("a", false, 1, false)], 0, 1));
    files.apply_failure(FilesFailure::Operation(FileError::AlreadyExists));
    let w = publish(&files);
    assert_eq!(w.error, Some(FileError::AlreadyExists));
    assert_eq!(w.row_count, 1);
}

#[test]
fn enter_requests_a_reload_and_leave_drops_it_and_the_editor() {
    let state = state(true);
    let mut files = FilesService::default();
    files.on_enter();
    assert_eq!(files.take_reload(), Some((FilePath::default(), 0)));
    assert!(publish(&files).busy);
    assert_eq!(files.take_reload(), None);

    files.apply_listing(listing("", &[row("a", false, 1, false)], 0, 1));
    tap_in(&mut files, &state, TAG_NEW);
    assert!(publish(&files).focused);
    files.on_leave();
    let w = publish(&files);
    assert!(!w.focused);
    assert_eq!(w.dialog, FileDialog::None);
    assert!(w.text.as_bytes().is_empty());
    assert_eq!(files.take_reload(), None);
}

#[test]
fn sizes_are_short_and_readable() {
    assert_eq!(&*format_size(0), b"0B");
    assert_eq!(&*format_size(1023), b"1023B");
    assert_eq!(&*format_size(1024), b"1K");
    assert_eq!(&*format_size(1536), b"1.5K");
    assert_eq!(&*format_size(2 * 1024 * 1024), b"2M");
    assert_eq!(&*format_size(3 * 1024 * 1024 + 512 * 1024), b"3.5M");
    assert_eq!(&*format_size(1024 * 1024 * 1024), b"1G");
}

fn layout_for(services: &Services, state: &DeviceState) -> Layout {
    let snapshot = FrameSnapshot {
        page: PageId::Files,
        backed: state.backed,
        pages: services.snapshot(PageId::Files),
        ..FrameSnapshot::default()
    };
    let mut ui = headless();
    descriptor(PageId::Files).view()(&snapshot, &mut ui);
    finish(&mut ui);
    let mut layout = ui.geometry();
    layout.set_page(PageId::Files.code());
    layout
}

fn tap_point(
    services: &mut Services,
    state: &DeviceState,
    x: u16,
    y: u16,
) -> Option<BusinessIntent> {
    let layout = layout_for(services, state);
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 10,
            at_ms: 1_000,
        }),
    };
    services.on_input(&op, state, &layout)
}

fn tap_tag(services: &mut Services, state: &DeviceState, tag: u16) -> Option<BusinessIntent> {
    let rect = layout_for(services, state)
        .rect(tag)
        .unwrap_or_else(|| panic!("tag {tag} is not declared"));
    tap_point(
        services,
        state,
        u16::try_from(rect.x + rect.w / 2).unwrap(),
        u16::try_from(rect.y + rect.h / 2).unwrap(),
    )
}

fn row_centre(services: &Services, state: &DeviceState, index: u8) -> (u16, u16) {
    let rect = layout_for(services, state)
        .rect(row_tag(index))
        .unwrap_or_else(|| panic!("row {index} is not declared"));
    (
        u16::try_from(rect.x + rect.w / 2).unwrap(),
        u16::try_from(rect.y + rect.h / 2).unwrap(),
    )
}

fn send_gesture(
    services: &mut Services,
    state: &DeviceState,
    event: GestureEvent,
) -> Option<BusinessIntent> {
    let layout = layout_for(services, state);
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    services.on_input(&op, state, &layout)
}

fn drag_row(
    services: &mut Services,
    state: &DeviceState,
    index: u8,
    dx: i32,
) -> Option<BusinessIntent> {
    let (x, y) = row_centre(services, state, index);
    send_gesture(services, state, GestureEvent::Press { id: 0, x, y });
    let moved_x = u16::try_from(i32::from(x) + dx).expect("fixture stays on the panel");
    let moved = send_gesture(
        services,
        state,
        GestureEvent::Drag {
            id: 0,
            x: moved_x,
            y,
            at_ms: 20,
        },
    );
    let lift = send_gesture(
        services,
        state,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 80,
            at_ms: 40,
        },
    );
    moved.or(lift)
}

fn swipe_row(
    services: &mut Services,
    state: &DeviceState,
    index: u8,
    dx: i32,
) -> Option<BusinessIntent> {
    let (x, y) = row_centre(services, state, index);
    send_gesture(services, state, GestureEvent::Press { id: 0, x, y });
    let end_x = u16::try_from(i32::from(x) + dx).expect("fixture stays on the panel");
    send_gesture(
        services,
        state,
        GestureEvent::Swipe {
            id: 0,
            direction: if dx < 0 {
                SwipeDirection::Left
            } else {
                SwipeDirection::Right
            },
            x,
            y,
            end_x,
            end_y: y,
            held_ms: 120,
            distance_px: dx.unsigned_abs() as u16,
            at_ms: 60,
        },
    )
}

fn open_row(services: &mut Services, state: &DeviceState, index: u8) {
    swipe_row(services, state, index, -i32::from(ACTIONS_W));
    let w = publish(&services.files);
    assert_eq!(w.row_open, Some(index));
    assert_eq!(w.row_reveal, ACTIONS_W);
    assert!(!w.row_settle && !w.row_drag);
}

fn long_press_row(services: &mut Services, state: &DeviceState, index: u8) {
    let (x, y) = row_centre(services, state, index);
    send_gesture(services, state, GestureEvent::Press { id: 0, x, y });
    send_gesture(
        services,
        state,
        GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 600,
        },
    );
}

#[test]
fn routed_taps_reach_rows_the_modal_answers_and_the_keyboard() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[row("dir", true, 0, false), row("note.txt", false, 4, false)],
        0,
        2,
    ));
    assert_eq!(
        tap_tag(&mut services, &state, row_tag(0)),
        Some(BusinessIntent::Files(FileIntent::Enter(0)))
    );

    open_row(&mut services, &state, 1);
    assert_eq!(tap_tag(&mut services, &state, delete_tag(1)), None);
    assert_eq!(publish(&services.files).dialog, FileDialog::Delete(1));
    let layout = layout_for(&services, &state);
    let layer = layout
        .rect(crate::shared::pages::files::TAG_DIALOG)
        .unwrap();
    let card = crate::shared::ui::widgets::dialog::card(layer);
    assert_eq!(
        tap_point(
            &mut services,
            &state,
            u16::try_from(card.x + card.w * 3 / 4).unwrap(),
            u16::try_from(card.bottom() - 10).unwrap(),
        ),
        Some(BusinessIntent::Files(FileIntent::Delete(1)))
    );
    assert_eq!(publish(&services.files).dialog, FileDialog::None);

    assert_eq!(tap_tag(&mut services, &state, TAG_NEW), None);
    assert!(publish(&services.files).focused);
    let layout = layout_for(&services, &state);
    let keys = layout
        .rect(keyboard::TAG)
        .expect("the editor raises the keyboard");
    let (x, y) = keyboard::key_centre(keys, 1);
    assert_eq!(tap_point(&mut services, &state, x, y), None);
    assert_eq!(publish(&services.files).text.as_bytes(), b"a");
    let layout = layout_for(&services, &state);
    let keys = layout.rect(keyboard::TAG).expect("the keyboard stays");
    let (x, y) = keyboard::key_centre(keys, 14);
    let intent = tap_point(&mut services, &state, x, y);
    assert!(matches!(
        intent,
        Some(BusinessIntent::Files(FileIntent::NewFolder { len: 1, .. }))
    ));
    assert!(!publish(&services.files).focused);
}

fn assert_fits(services: &Services, state: &DeviceState, label: &str) {
    let snapshot = FrameSnapshot {
        page: PageId::Files,
        backed: state.backed,
        pages: services.snapshot(PageId::Files),
        ..FrameSnapshot::default()
    };
    let mut ui = headless();
    descriptor(PageId::Files).view()(&snapshot, &mut ui);
    let declared = ui.tags().count();
    finish(&mut ui);
    let mut seen = Vec::new();
    for (tag, _) in ui.geometry().tags() {
        assert!(!seen.contains(&tag), "{label}: tag {tag} twice");
        seen.push(tag);
    }
    assert_eq!(seen.len(), declared, "{label}: lost a declared tag");
    for rect in ui.rects() {
        assert!(
            rect.x >= 0
                && rect.y >= 0
                && rect.x + rect.w <= PANEL_COLUMNS as i32
                && rect.y + rect.h <= CONTENT_BOTTOM as i32,
            "{label}: {rect:?} leaves the panel"
        );
    }
}

#[test]
fn the_files_page_fits_every_browser_state_and_editor() {
    let state = state(true);
    let mut services = Services::default();
    assert_fits(&services, &state, "unloaded");
    services
        .files
        .apply_failure(FilesFailure::Listing(FileError::Unavailable));
    assert_fits(&services, &state, "unavailable");
    services.files.apply_listing(listing("", &[], 0, 0));
    assert_fits(&services, &state, "empty");
    let rows = [
        row("recordings", true, 0, false),
        row("recording-0.vlr", false, 4096, true),
        row(
            "a-very-long-file-name-that-must-be-clipped.txt",
            false,
            1_500_000,
            false,
        ),
        row("c", false, 0, false),
        row("d", false, 1024, false),
        row("e", false, 2 * 1024 * 1024, false),
    ];
    let mut full = listing("", &rows, 0, 14);
    full.playing = Some(0);
    services.files.apply_listing(full);
    services.files.sync_playing(Some(0));
    assert_fits(&services, &state, "full");
    services.files.apply_listing(listing(
        "logs",
        &[row("system.log", false, 99, false)],
        0,
        1,
    ));
    services
        .files
        .apply_failure(FilesFailure::Operation(FileError::Busy));
    assert_fits(&services, &state, "error");
    services.files.apply_listing(listing(
        "logs",
        &[row("system.log", false, 99, false)],
        0,
        1,
    ));
    open_row(&mut services, &state, 0);
    assert_fits(&services, &state, "row open");
    tap_tag(&mut services, &state, delete_tag(0));
    assert_fits(&services, &state, "delete dialog");
    let dialog_rect = layout_for(&services, &state)
        .rect(crate::shared::pages::files::TAG_DIALOG)
        .expect("delete dialog layer");
    let card = crate::shared::ui::widgets::dialog::card(dialog_rect);
    tap_point(
        &mut services,
        &state,
        u16::try_from(card.x + card.w / 4).unwrap(),
        u16::try_from(card.bottom() - 10).unwrap(),
    );
    assert_eq!(publish(&services.files).dialog, FileDialog::None);
    tap_tag(&mut services, &state, TAG_NEW);
    assert_fits(&services, &state, "new editor");
    let layout = layout_for(&services, &state);
    let keys = layout.rect(keyboard::TAG).expect("keyboard");
    let (x, y) = keyboard::key_centre(keys, 14);
    tap_point(&mut services, &state, x, y);
    tap_tag(&mut services, &state, TAG_NEW);
    key(&mut services.files, &state, Key::Char(b'/'));
    key(&mut services.files, &state, Key::Cancel);
    assert!(publish(&services.files).invalid);
    assert_fits(&services, &state, "invalid editor");
}

#[test]
fn the_files_editor_docks_the_field_above_an_opaque_keyboard() {
    use crate::shared::ui::foundation::theme::Theme;
    use iot_core::light::rgb565;
    use iot_core::ui::panel::PANEL_COLUMNS;

    let accent = rgb565(Theme::PANEL.accent.rgb888());
    let danger = rgb565(Theme::PANEL.danger.rgb888());
    for invalid in [false, true] {
        let state = state(true);
        let mut services = Services::default();
        services.files.apply_listing(listing("", &[], 0, 0));
        assert_eq!(tap_tag(&mut services, &state, TAG_NEW), None);
        if invalid {
            key(&mut services.files, &state, Key::Char(b'/'));
            key(&mut services.files, &state, Key::Cancel);
            assert!(publish(&services.files).invalid);
            assert!(publish(&services.files).focused);
        }
        let snapshot = FrameSnapshot {
            page: PageId::Files,
            backed: state.backed,
            pages: services.snapshot(PageId::Files),
            ..FrameSnapshot::default()
        };
        let layout = layout_for(&services, &state);
        let field = layout.rect(TAG_FIELD).expect("the input field");
        let keys = layout.rect(keyboard::TAG).expect("the keyboard");
        assert_eq!(field.y, 8, "the input band starts below the top margin");
        assert_eq!(field.h, 44, "the field stays one touch target tall");
        assert_eq!(field.bottom(), keys.y, "the field sits on the keyboard");
        assert_eq!(keys.h, i32::from(keyboard::H));
        assert_eq!(keys.bottom(), CONTENT_BOTTOM as i32);
        assert_eq!(keys.x, 0);
        assert_eq!(keys.w, PANEL_COLUMNS as i32);

        let frame = crate::services::tests::render_snapshot(&snapshot, false);
        let pixel = |x: i32, y: i32| {
            let at = (y as usize * PANEL_COLUMNS + x as usize) * 2;
            u16::from_be_bytes([frame[at], frame[at + 1]])
        };
        let border = if invalid { danger } else { accent };
        assert_eq!(
            pixel(field.x + 10, field.y),
            border,
            "the field border follows the validity state"
        );
        for y in keys.y..keys.bottom() {
            for x in keys.x..keys.right() {
                let color = pixel(x, y);
                assert_ne!(color, accent, "({x}, {y}) leaked the focused border");
                assert_ne!(color, danger, "({x}, {y}) leaked the invalid border");
            }
        }
    }
}

#[test]
fn a_dark_and_a_light_theme_reach_the_files_browser_pixels() {
    use iot_core::ui::ThemeId;

    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[
            row("dir", true, 0, false),
            row("note.txt", false, 40, false),
        ],
        0,
        2,
    ));
    let snapshot = |theme| FrameSnapshot {
        page: PageId::Files,
        backed: state.backed,
        theme,
        pages: services.snapshot(PageId::Files),
        ..FrameSnapshot::default()
    };
    let dark = crate::services::tests::render_snapshot(&snapshot(ThemeId::Dark), false);
    let light = crate::services::tests::render_snapshot(&snapshot(ThemeId::Light), false);
    assert_ne!(dark, light);
}

#[test]
fn the_files_page_rows_and_controls_are_touch_sized() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[
            row("dir", true, 0, false),
            row("note.txt", false, 4, false),
            row("recording-0.vlr", false, 4096, true),
        ],
        0,
        3,
    ));
    let layout = layout_for(&services, &state);
    for tag in [TAG_REFRESH, TAG_UP, TAG_NEW, TAG_PREV, TAG_NEXT] {
        let rect = layout.rect(tag).expect("toolbar button is laid out");
        assert!(
            rect.w >= TOUCH_MIN as i32 && rect.h >= TOUCH_MIN as i32,
            "toolbar tag {tag} is {}x{}",
            rect.w,
            rect.h
        );
    }
    for index in 0..3u8 {
        let name = layout.rect(row_tag(index)).expect("row is laid out");
        assert!(name.h >= TOUCH_MIN as i32, "row {index} is {} high", name.h);
        assert!(layout.rect(rename_tag(index)).is_none());
        assert!(layout.rect(delete_tag(index)).is_none());
    }
    let mut services = services;
    open_row(&mut services, &state, 0);
    let layout = layout_for(&services, &state);
    for tag in [rename_tag(0), delete_tag(0)] {
        let rect = layout.rect(tag).expect("row action is laid out");
        assert_eq!(rect.w, i32::from(ACTION_W));
        assert!(
            rect.w >= TOUCH_MIN as i32 && rect.h >= TOUCH_MIN as i32,
            "action {tag} is {}x{}",
            rect.w,
            rect.h
        );
    }
    assert!(layout.rect(rename_tag(1)).is_none());
}

#[test]
fn compact_files_toolbar_groups_controls_without_leaving_the_panel() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[
            row("a.txt", false, 1, false),
            row("b.txt", false, 2, false),
            row("c.txt", false, 3, false),
        ],
        3,
        14,
    ));
    let layout = layout_for(&services, &state);
    let tags = [TAG_UP, TAG_NEW, TAG_PREV, TAG_PAGE, TAG_NEXT, TAG_REFRESH];
    let rects: Vec<Rect> = tags
        .into_iter()
        .map(|tag| {
            layout
                .rect(tag)
                .unwrap_or_else(|| panic!("tag {tag} missing"))
        })
        .collect();
    let top = rects[0].y;
    for rect in &rects {
        assert_eq!(rect.y, top);
        assert_eq!(rect.h, i32::from(files::TOOLBAR_H));
    }
    for pair in rects.windows(2) {
        assert!(
            pair[0].right() <= pair[1].x,
            "{:?} overlaps {:?}",
            pair[0],
            pair[1]
        );
    }
    let page = layout.rect(TAG_PAGE).expect("page indicator");
    assert!(page.w > 0);
    let row = layout.rect(row_tag(0)).expect("first row");
    assert_eq!(rects[0].x, row.x);
    assert_eq!(rects[5].right(), row.right());
    let list_bottom = layout.rect(row_tag(2)).expect("last row").bottom();
    assert!(top >= list_bottom);
    assert!(row.right() <= PANEL_COLUMNS as i32);
}

#[test]
fn the_files_page_declaration_fits_every_language() {
    crate::services::testkit::assert_single_declaration::<FilesService>(PageId::Files);
}

#[test]
fn a_swipe_snaps_at_half_and_the_snapshot_carries_the_row_state() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[
            row("a.txt", false, 1, false),
            row("b.txt", false, 2, false),
            row("c.txt", false, 3, false),
        ],
        0,
        3,
    ));

    let (x, y) = row_centre(&services, &state, 0);
    send_gesture(&mut services, &state, GestureEvent::Press { id: 0, x, y });
    send_gesture(
        &mut services,
        &state,
        GestureEvent::Drag {
            id: 0,
            x: u16::try_from(i32::from(x) - 40).unwrap(),
            y,
            at_ms: 20,
        },
    );
    let dragging = publish(&services.files);
    assert_eq!(dragging.row_open, Some(0));
    assert_eq!(dragging.row_reveal, 40);
    assert!(dragging.row_drag);
    assert!(!dragging.row_settle);
    assert!(!dragging.animating());

    send_gesture(
        &mut services,
        &state,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 80,
            at_ms: 40,
        },
    );
    let settling = publish(&services.files);
    assert!(!settling.row_drag);
    assert!(settling.row_settle);
    assert_eq!(settling.row_open, Some(0));
    assert!(settling.animating());
    services.tick(PageId::Files, 60);
    let closed = publish(&services.files);
    assert_eq!(closed.row_open, None);
    assert_eq!(closed.row_reveal, 0);
    assert!(!closed.row_settle);

    drag_row(&mut services, &state, 0, -70);
    let opening = publish(&services.files);
    assert_eq!(opening.row_open, Some(0));
    assert_eq!(opening.row_reveal, 70);
    assert!(opening.row_settle);
    services.tick(PageId::Files, 100);
    let open = publish(&services.files);
    assert_eq!(open.row_open, Some(0));
    assert_eq!(open.row_reveal, ACTIONS_W);
    assert!(!open.row_settle);
    assert!(!open.animating());
}

#[test]
fn swiping_another_row_closes_the_open_one_and_closing_gestures_clear_it() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[
            row("a.txt", false, 1, false),
            row("b.txt", false, 2, false),
            row("c.txt", false, 3, false),
        ],
        0,
        6,
    ));

    open_row(&mut services, &state, 0);
    open_row(&mut services, &state, 1);
    let w = publish(&services.files);
    assert_eq!(w.row_open, Some(1));
    assert_eq!(w.row_reveal, ACTIONS_W);

    // A tap elsewhere closes the row without firing what lies beneath.
    let (x, y) = row_centre(&services, &state, 1);
    let _ = (x, y);
    assert_eq!(tap_point(&mut services, &state, 140, 40), None);
    assert_eq!(publish(&services.files).row_open, None);

    // Tapping another row only dismisses the open action strip.
    open_row(&mut services, &state, 0);
    let (x, y) = row_centre(&services, &state, 2);
    assert_eq!(tap_point(&mut services, &state, x, y), None);
    let w = publish(&services.files);
    assert_eq!(w.row_open, None);
    assert_eq!(w.row_reveal, 0);

    // Turning the page closes the open row before emitting.
    open_row(&mut services, &state, 0);
    assert_eq!(
        tap_tag(&mut services, &state, TAG_NEXT),
        Some(BusinessIntent::Files(FileIntent::NextPage))
    );
    assert_eq!(publish(&services.files).row_open, None);

    // Refreshing does too.
    open_row(&mut services, &state, 0);
    assert_eq!(
        tap_tag(&mut services, &state, TAG_REFRESH),
        Some(BusinessIntent::Files(FileIntent::Refresh))
    );
    assert_eq!(publish(&services.files).row_open, None);

    // A right swipe on the content slides it closed.
    open_row(&mut services, &state, 0);
    swipe_row(&mut services, &state, 0, i32::from(ACTIONS_W));
    let w = publish(&services.files);
    assert_eq!(w.row_open, None);
    assert_eq!(w.row_reveal, 0);
}

#[test]
fn action_tags_appear_only_at_full_reveal_and_rename_uses_the_row() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[row("a.txt", false, 1, false), row("b.txt", false, 2, false)],
        0,
        2,
    ));
    let closed = layout_for(&services, &state);
    assert_eq!(
        closed.rect(row_tag(0)),
        Some(closed.rect(row_tag(0)).unwrap())
    );
    assert!(closed.rect(rename_tag(0)).is_none());
    assert!(closed.rect(delete_tag(0)).is_none());

    // Partial reveal paints the strip without declaring either action tag.
    let (x, y) = row_centre(&services, &state, 0);
    send_gesture(&mut services, &state, GestureEvent::Press { id: 0, x, y });
    send_gesture(
        &mut services,
        &state,
        GestureEvent::Drag {
            id: 0,
            x: u16::try_from(i32::from(x) - 30).unwrap(),
            y,
            at_ms: 20,
        },
    );
    let partial = layout_for(&services, &state);
    assert!(partial.rect(rename_tag(0)).is_none());
    assert!(partial.rect(delete_tag(0)).is_none());
    send_gesture(
        &mut services,
        &state,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 80,
            at_ms: 40,
        },
    );
    services.tick(PageId::Files, 60);

    open_row(&mut services, &state, 0);
    let open = layout_for(&services, &state);
    assert!(open.rect(rename_tag(0)).is_some());
    assert!(open.rect(delete_tag(0)).is_some());
    assert!(open.rect(rename_tag(1)).is_none());
    assert!(open.rect(delete_tag(1)).is_none());

    assert_eq!(tap_tag(&mut services, &state, rename_tag(0)), None);
    let w = publish(&services.files);
    assert!(w.focused);
    assert_eq!(w.dialog, FileDialog::Rename(0));
    assert_eq!(w.text.as_bytes(), b"a.txt");
    assert_eq!(w.row_open, None);
}

#[test]
fn long_press_opens_the_same_rename_and_delete_menu() {
    let state = state(true);
    let mut services = Services::default();
    services.files.apply_listing(listing(
        "",
        &[row("a.txt", false, 1, false), row("b.txt", false, 2, false)],
        0,
        2,
    ));

    long_press_row(&mut services, &state, 1);
    let w = publish(&services.files);
    assert_eq!(w.menu_row, Some(1));
    assert!(w.marquee == false);
    let layout = layout_for(&services, &state);
    let card = layout.rect(TAG_MENU).expect("menu card is laid out");
    assert_eq!(
        layout.rect(TAG_MENU_DISMISS),
        Some(Rect::new(0, 0, PANEL_COLUMNS as i32, CONTENT_BOTTOM as i32))
    );
    assert_eq!(
        tap_point(
            &mut services,
            &state,
            u16::try_from(card.x + card.w / 2).unwrap(),
            u16::try_from(card.y + 25).unwrap(),
        ),
        None
    );
    let w = publish(&services.files);
    assert_eq!(w.menu_row, None);
    assert!(w.focused);
    assert_eq!(w.dialog, FileDialog::Rename(1));
    assert_eq!(w.text.as_bytes(), b"b.txt");
    let _ = key(&mut services.files, &state, Key::Cancel);
    let _ = key(&mut services.files, &state, Key::Cancel);
    assert!(!publish(&services.files).focused);

    long_press_row(&mut services, &state, 0);
    let layout = layout_for(&services, &state);
    let card = layout.rect(TAG_MENU).expect("menu card is laid out");
    assert_eq!(
        tap_point(
            &mut services,
            &state,
            u16::try_from(card.x + card.w / 2).unwrap(),
            u16::try_from(card.y + 69).unwrap(),
        ),
        None
    );
    let w = publish(&services.files);
    assert_eq!(w.menu_row, None);
    assert_eq!(w.dialog, FileDialog::Delete(0));

    // Cancel the confirmation, then dismiss the menu by tapping outside the card.
    let layout = layout_for(&services, &state);
    let layer = layout
        .rect(crate::shared::pages::files::TAG_DIALOG)
        .unwrap();
    let card = crate::shared::ui::widgets::dialog::card(layer);
    assert_eq!(
        tap_point(
            &mut services,
            &state,
            u16::try_from(card.x + card.w / 4).unwrap(),
            u16::try_from(card.bottom() - 10).unwrap(),
        ),
        None
    );
    assert_eq!(publish(&services.files).dialog, FileDialog::None);
    long_press_row(&mut services, &state, 0);
    assert_eq!(publish(&services.files).menu_row, Some(0));
    assert_eq!(tap_point(&mut services, &state, 2, 2), None);
    assert_eq!(publish(&services.files).menu_row, None);
    assert_eq!(publish(&services.files).dialog, FileDialog::None);
}

#[test]
fn compact_row_typography_fits_maximum_name_lengths() {
    let state = state(true);
    let mut services = Services::default();
    let long = "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";
    let other = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM.log";
    services.files.apply_listing(listing(
        "",
        &[
            row(long, false, 1, false),
            row("note.txt", false, 2, false),
            row(other, false, 3, false),
        ],
        0,
        3,
    ));
    assert_eq!(files::NAME_FONT, Metrics::ROOT as u16);
    assert_eq!(long.len(), crate::shared::model::FILE_NAME_BYTES);
    assert_eq!(name_overflow(long.as_bytes(), false, 1), 0);
    assert_eq!(name_overflow(b"note.txt", false, 2), 0);

    let clipped = b"WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW.txt";
    assert!(name_overflow(clipped, false, 1) > 0);
    let metrics = Metrics::at(files::NAME_FONT);
    let (head, tail, truncated) = middle_fit(clipped, 120, metrics);
    assert!(truncated);
    assert!(head > 0);
    assert!(clipped[tail..].ends_with(b".txt"));

    let idle = publish(&services.files);
    assert!(!idle.marquee);
    assert_eq!(idle.marquee_offset, 0);
    services.tick(PageId::Files, 90);
    assert_eq!(publish(&services.files).marquee_offset, 0);

    open_row(&mut services, &state, 0);
    assert!(!publish(&services.files).marquee);
    services.tick(PageId::Files, 90);
    let offset = publish(&services.files).marquee_offset;
    assert_eq!(offset, 0);
    open_row(&mut services, &state, 2);
    assert!(!publish(&services.files).marquee);
    services.tick(PageId::Files, 90);
    assert_eq!(publish(&services.files).marquee_offset, 0);
    tap_point(&mut services, &state, 140, 40);
    assert_eq!(publish(&services.files).row_open, None);
}
