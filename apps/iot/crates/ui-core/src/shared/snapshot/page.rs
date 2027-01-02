//! What each page publishes beyond the state it read.

use crate::drivers::http::URL_BYTES;
use crate::light::Rgb;
use crate::shared::model::{
    FILE_NAME_BYTES, FILE_ROWS, FileError, FilePath, LogConfig, MonthDay, NetworkView,
    SNTP_SERVER_BYTES, ScrollBarMode, TimeOfDay,
};
use crate::shared::route::PageId;
use crate::shared::ui::foundation::selection::Selection;
use crate::shared::ui::interaction::scroll::{BAR, Scroll};
use crate::shared::ui::widgets::EmptyTone;
use crate::shared::ui::widgets::keyboard::{FIELD_BYTES, Text};
use crate::shared::ui::widgets::list;
use crate::shared::ui::widgets::toast::Tone as ToastTone;
use crate::shared::ui::widgets::wheel::WheelViewData;
use crate::ui::text::frame_fingerprint;
use crate::ui::{MAX_SCROLL_AREAS, PaintScreen, Rect, ScrollInfo, Ui};

use super::FrameSnapshot;

/// The text page uses two.
pub const TEXT_AREAS: usize = 2;

/// Each line is one declaration box, so this and [`MAX_NODES`] move together; a longer
/// paragraph truncates with `…`.
pub const TEXT_LINES: usize = 25;

pub const TEXT_ROWS: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextLine {
    pub start: u16,
    pub end: u16,
    pub width: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollAreaViewData {
    pub rect: Rect,
    /// Its reading includes the offset, so a shift redraws it.
    pub header: Rect,
    pub gutter: Rect,
    pub offset: i16,
    pub max: i16,
    /// Zero hides the thumb.
    pub bar_alpha: u8,
}

impl ScrollAreaViewData {
    pub fn of(area: ScrollInfo, bar_alpha: u8) -> Self {
        let max = area.max();
        Self {
            rect: area.rect,
            header: Rect::default(),
            gutter: Rect::new(
                area.rect.right() + i32::from(BAR),
                area.rect.y,
                i32::from(BAR),
                area.rect.h,
            ),
            offset: area.offset,
            max,
            bar_alpha: if max > 0 { bar_alpha } else { 0 },
        }
    }

    /// The header takes the gutter beside it into its width, since its reading includes the
    /// offset.
    pub fn with_header(area: ScrollInfo, bar_alpha: u8, header_px: i32, gutter_px: i32) -> Self {
        let mut view = Self::of(area, bar_alpha);
        view.header = Rect::new(
            area.rect.x,
            area.rect.y - header_px,
            area.rect.w + gutter_px,
            header_px,
        );
        view
    }
}

/// A page answers `None` when anything but the offsets inside its boxes changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollShift {
    pub areas: [ScrollAreaViewData; MAX_SCROLL_AREAS],
    pub shift: [i16; MAX_SCROLL_AREAS],
    pub count: u8,
}

pub fn shift(prev: &FrameSnapshot, next: &FrameSnapshot) -> Option<ScrollShift> {
    if prev.page != next.page || !prev.pages.settled_eq(&next.pages) {
        return None;
    }
    let before = prev.pages.scroll.views();
    let after = next.pages.scroll.views();
    if before.len() != after.len() || after.is_empty() {
        return None;
    }
    let count = after.len().min(MAX_SCROLL_AREAS);
    let mut shift = [0i16; MAX_SCROLL_AREAS];
    for slot in 0..count {
        if before[slot].rect.w <= 0 || before[slot].rect.h <= 0 {
            return None;
        }
        shift[slot] = after[slot].offset.wrapping_sub(before[slot].offset);
    }
    let stopped = prev.pages.scroll.moving && !next.pages.scroll.moving;
    if !stopped && shift[..count].iter().all(|&delta| delta == 0) {
        return None;
    }
    Some(ScrollShift::new(after, &shift[..count]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollFrame {
    pub areas: [ScrollAreaViewData; MAX_SCROLL_AREAS],
    pub moving: bool,
    /// The mode the page asked for, before the content-fit clamp.
    pub mode: ScrollBarMode,
    /// An auto bar still holding or fading keeps the frame loop awake.
    pub bar_active: bool,
    pub count: u8,
}

impl Default for ScrollFrame {
    fn default() -> Self {
        Self {
            areas: [ScrollAreaViewData::default(); MAX_SCROLL_AREAS],
            moving: false,
            mode: ScrollBarMode::Auto,
            bar_active: false,
            // Drawn before a page measured its regions, so it must not be shorter than the
            // widest page.
            count: MAX_SCROLL_AREAS as u8,
        }
    }
}

impl ScrollFrame {
    pub fn of<const N: usize>(scroll: &Scroll<N>) -> Self {
        Self::of_with(scroll, None)
    }

    pub fn of_with<const N: usize>(scroll: &Scroll<N>, mode: Option<ScrollBarMode>) -> Self {
        let mode = mode.unwrap_or(scroll.config().bar);
        let views: [ScrollAreaViewData; N] = core::array::from_fn(|index| {
            ScrollAreaViewData::of(scroll.areas()[index], scroll.bar_alpha(index, mode))
        });
        Self::new(&views, scroll.moving()).with_bar(mode, scroll.bar_active())
    }

    pub fn new(views: &[ScrollAreaViewData], moving: bool) -> Self {
        let mut frame = Self::default();
        let count = views.len().min(MAX_SCROLL_AREAS);
        frame.areas[..count].copy_from_slice(&views[..count]);
        frame.count = count as u8;
        frame.moving = moving;
        frame
    }

    /// Only an auto bar keeps the loop awake.
    pub fn with_bar(mut self, mode: ScrollBarMode, active: bool) -> Self {
        self.mode = mode;
        self.bar_active = mode == ScrollBarMode::Auto && active;
        self
    }

    pub fn views(&self) -> &[ScrollAreaViewData] {
        &self.areas[..usize::from(self.count)]
    }

    pub fn first(&self) -> ScrollAreaViewData {
        self.areas[0]
    }

    fn settled(self) -> Self {
        let mut out = self;
        for area in &mut out.areas {
            area.offset = 0;
        }
        out.moving = false;
        out
    }
}

impl ScrollShift {
    pub fn new(areas: &[ScrollAreaViewData], shift: &[i16]) -> Self {
        let mut moved = Self::default();
        let count = areas.len().min(shift.len()).min(MAX_SCROLL_AREAS);
        moved.areas[..count].copy_from_slice(&areas[..count]);
        moved.shift[..count].copy_from_slice(&shift[..count]);
        moved.count = count as u8;
        moved
    }

    pub fn views(&self) -> &[ScrollAreaViewData] {
        &self.areas[..usize::from(self.count)]
    }

    pub fn shifts(&self) -> &[i16] {
        &self.shift[..usize::from(self.count)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSnapshot {
    pub lines: [TextLine; TEXT_LINES],
    pub line_count: u8,
    pub rows: [u16; TEXT_ROWS],
    pub missing: u16,
    pub ascii: bool,
    pub selection: Option<Selection>,
    /// 0 is the paragraph, 1 the glyph rows.
    pub active: u8,
    /// The current document window, copied from the bounded page buffer.
    pub window: [u8; crate::shared::text::TEXT_WINDOW_BYTES],
    pub window_len: u16,
    /// True for a file opened from storage; false is the built-in specimen page.
    pub file: bool,
    pub page: u16,
    pub more: bool,
    pub limited: bool,
}

impl Default for TextSnapshot {
    fn default() -> Self {
        Self {
            lines: [TextLine::default(); TEXT_LINES],
            line_count: 0,
            rows: [0; TEXT_ROWS],
            missing: 0,
            ascii: false,
            selection: None,
            active: 0,
            window: [0; crate::shared::text::TEXT_WINDOW_BYTES],
            window_len: 0,
            file: false,
            page: 0,
            more: false,
            limited: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WidgetsSnapshot {
    pub spinning: bool,
    /// One bit each: filled, outlined, bare, chip A, chip B.
    pub selected: u8,
    pub switch: bool,
    pub check: bool,
    pub radio: u8,
    pub slider: u8,
    pub focus: bool,
    pub choice: u8,
    pub tile: bool,
    pub group: u8,
    pub split: u8,
    pub toggle: u16,
    pub fab: bool,
    pub marquee: bool,
    /// Travelled, in panel pixels.
    pub marquee_offset: u16,
    /// Zero when nothing is pressed.
    pub pressed: u16,
    pub spinner: u8,
    pub text: Text<FIELD_BYTES>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AdvancedSnapshot {
    pub nav: u8,
    pub tab: u8,
    pub segment: u8,
    pub step: u8,
    pub open: bool,
    pub action: bool,
    pub page: u8,
    pub pager: u8,
    /// In panel pixels.
    pub drag: i16,
    pub carousel: u8,
    pub carousel_drag: i16,
    pub autoplay: bool,
    /// In whole percent.
    pub progress: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannerSnapshot {
    pub date: MonthDay,
    pub time: TimeOfDay,
    pub rating: u8,
    pub hue: u8,
    pub sat: u8,
    pub val: u8,
    pub inline: WheelViewData,
    pub dialog: PickerViewData,
}

impl Default for PlannerSnapshot {
    fn default() -> Self {
        Self {
            date: MonthDay {
                year: 2026,
                month: 11,
                day: 26,
            },
            time: TimeOfDay {
                hour: 9,
                minute: 5,
                second: 30,
            },
            rating: 4,
            hue: 170,
            sat: 200,
            val: 240,
            inline: WheelViewData {
                position: 9 * 256,
                count: 24,
                wrap: true,
                moving: false,
            },
            dialog: PickerViewData::default(),
        }
    }
}

/// Which picker dialog is up; `None` keeps the page alone.
pub use crate::shared::ui::widgets::picker::{PickerOpen, PickerViewData};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordsSnapshot {
    pub tree: Option<u8>,
    /// One bit per sample tree row, so a branch keeps its state across frames.
    pub open: u8,
    pub entry: Option<u8>,
    pub cell: Option<u16>,
    pub order: [u8; 5],
    pub lifted: Option<u8>,
    pub target: Option<u8>,
    pub seed: u16,
}

impl Default for RecordsSnapshot {
    fn default() -> Self {
        Self {
            tree: None,
            open: 0b1001,
            entry: None,
            cell: None,
            order: [0, 1, 2, 3, 4],
            lifted: None,
            target: None,
            seed: 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FeedbackSnapshot {
    pub banner: bool,
    pub skeleton: bool,
    pub overlay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastSnapshot {
    pub open: bool,
    pub text: &'static [u8],
    pub action: &'static [u8],
    pub action_tag: u16,
    pub tone: ToastTone,
    pub tag: u16,
}

impl Default for ToastSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            text: b"",
            action: b"",
            action_tag: 0,
            tone: ToastTone::Info,
            tag: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtendedSnapshot {
    pub focus: bool,
    pub chips: u8,
    pub form_error: bool,
    pub number: u16,
    pub key: Option<u8>,
    pub range_low: u8,
    pub range_high: u8,
    pub reveal: bool,
    pub otp_focus: Option<u8>,
    pub combo_open: bool,
    pub combo: Option<u8>,
    pub text: Text<FIELD_BYTES>,
}

/// The rows and results live in [`FrameSnapshot::http`](super::FrameSnapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HttpSnapshot {
    pub text: Text<URL_BYTES>,
    pub focused: bool,
    pub open: bool,
    pub invalid: bool,
    pub spinner: u8,
}

/// The address, key and counters live in [`FrameSnapshot::server`](super::FrameSnapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServerSnapshot {
    pub revealed: bool,
}

/// The certificate names field's capacity: four 48-byte names plus separators.
pub const NAMES_BYTES: usize = 200;

/// The custom numeric input's capacity: five KiB digits plus slack.
pub const LOG_INPUT_BYTES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemSnapshot {
    pub focused: bool,
    pub text: Text<NAMES_BYTES>,
    pub seeded: bool,
    pub invalid: bool,
    pub confirm: bool,
    pub regen: bool,
    pub log_editing: bool,
    pub log_draft: Option<LogConfig>,
    pub log_field: Option<u8>,
    pub log_confirm: bool,
    pub log_invalid: bool,
    pub log_focused: bool,
    pub log_text: Text<LOG_INPUT_BYTES>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChartSnapshot {
    pub column: Option<u8>,
    pub gauge: u8,
    pub line: Option<u8>,
    pub area: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataSnapshot {
    pub table: Option<u8>,
    pub data: Option<u8>,
    pub tree: Option<u8>,
    pub picks: [u8; 2],
    pub reveal: i16,
    pub empty: EmptyTone,
    pub dialog: bool,
    pub menu: u8,
    pub sheet: u8,
    pub menu_open: bool,
    pub sheet_open: bool,
    /// The trigger's bottom edge, where the menu hangs.
    pub menu_anchor: i16,
    pub context_open: bool,
    pub context_anchor: i16,
    pub context_item: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollDemoSnapshot {
    pub mode: ScrollBarMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileDialog {
    #[default]
    None,
    Delete(u8),
    NewFolder,
    Rename(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileRow {
    pub name: [u8; FILE_NAME_BYTES],
    pub name_len: u8,
    pub is_dir: bool,
    pub size: u64,
    pub playable: bool,
    pub playing: bool,
}

impl FileRow {
    pub fn name(&self) -> &[u8] {
        &self.name[..usize::from(self.name_len).min(FILE_NAME_BYTES)]
    }

    pub fn set_name(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(FILE_NAME_BYTES);
        self.name = [0; FILE_NAME_BYTES];
        self.name[..len].copy_from_slice(&bytes[..len]);
        self.name_len = len as u8;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilesSnapshot {
    pub path: FilePath,
    pub rows: [FileRow; FILE_ROWS],
    pub row_count: u8,
    pub total: u16,
    pub page: u16,
    pub pages: u16,
    pub can_prev: bool,
    pub can_next: bool,
    pub has_space: bool,
    pub space_total: u64,
    pub space_free: u64,
    pub busy: bool,
    pub loaded: bool,
    pub error: Option<FileError>,
    pub dialog: FileDialog,
    pub text: Text<FILE_NAME_BYTES>,
    pub focused: bool,
    pub invalid: bool,
    pub playing: Option<u8>,
    /// The row whose swipe actions are showing, or the row being dragged/settled.
    pub row_open: Option<u8>,
    /// How far the content of `row_open` has slid left, in pixels.
    pub row_reveal: i16,
    pub row_drag: bool,
    pub row_settle: bool,
    /// The row whose long-press menu is open, and where the menu stands.
    pub menu_row: Option<u8>,
    pub menu_x: i16,
    pub menu_y: i16,
    pub marquee: bool,
    pub marquee_offset: u16,
}

impl FilesSnapshot {
    pub fn rows(&self) -> &[FileRow] {
        &self.rows[..usize::from(self.row_count).min(FILE_ROWS)]
    }

    pub fn animating(&self) -> bool {
        self.row_settle || self.marquee
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListSnapshot {
    pub view: list::ListViewData,
    /// The loaded prefix and the deletions, which the painter rebuilds its rows from.
    pub loaded: u16,
    pub removed: u64,
}

/// Which PCF8591 menu the Env page has open; the anchor and target are view state only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvMenu {
    pub address: u8,
    /// `None` is the module preset menu; `Some(0..=3)` is one `AIN` channel.
    pub channel: Option<u8>,
    pub anchor: i16,
}

impl EnvMenu {
    pub const fn preset(address: u8, anchor: i16) -> Self {
        Self {
            address,
            channel: None,
            anchor,
        }
    }

    pub const fn channel(address: u8, channel: u8, anchor: i16) -> Self {
        Self {
            address,
            channel: Some(channel),
            anchor,
        }
    }

    pub const fn valid(self) -> bool {
        self.address >= 0x48
            && self.address <= 0x4F
            && match self.channel {
                Some(channel) => channel < 4,
                None => true,
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvSnapshot {
    pub show_missing: bool,
    pub missing_open: bool,
    pub menu: Option<EnvMenu>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClockSnapshot {
    pub draft: Option<crate::shared::model::CivilTime>,
    pub dialog: PickerViewData,
    pub focused: bool,
    pub text: Text<SNTP_SERVER_BYTES>,
    pub seeded: bool,
    pub invalid: bool,
    pub choice: Option<u8>,
    pub open: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PageSnapshot {
    pub network: NetworkView,
    pub scroll: ScrollFrame,
    pub text: TextSnapshot,
    pub widgets: WidgetsSnapshot,
    pub advanced: AdvancedSnapshot,
    pub feedback: FeedbackSnapshot,
    pub toast: ToastSnapshot,
    pub extended: ExtendedSnapshot,
    pub http_page: HttpSnapshot,
    pub server_page: ServerSnapshot,
    pub system_page: SystemSnapshot,
    pub env: EnvSnapshot,
    pub clock: ClockSnapshot,
    pub chart: ChartSnapshot,
    pub data: DataSnapshot,
    pub planner: PlannerSnapshot,
    pub records: RecordsSnapshot,
    pub list: ListSnapshot,
    pub scroll_demo: ScrollDemoSnapshot,
    pub files: FilesSnapshot,
}

// Compare the page payloads most likely to animate first, keeping the common change to a few
// dozen bytes instead of the whole 1.4 KB record.
impl PartialEq for PageSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.widgets == other.widgets
            && self.scroll == other.scroll
            && self.text == other.text
            && self.advanced == other.advanced
            && self.feedback == other.feedback
            && self.toast == other.toast
            && self.planner == other.planner
            && self.records == other.records
            && self.list == other.list
            && self.data == other.data
            && self.chart == other.chart
            && self.extended == other.extended
            && self.http_page == other.http_page
            && self.server_page == other.server_page
            && self.system_page == other.system_page
            && self.env == other.env
            && self.clock == other.clock
            && self.network == other.network
            && self.scroll_demo == other.scroll_demo
            && self.files == other.files
    }
}

impl Eq for PageSnapshot {}

impl PageSnapshot {
    /// Zeroes offsets and glide flags, so frames equal here differ only in where boxes are
    /// scrolled to.
    pub fn settled(&self) -> Self {
        let mut out = *self;
        out.scroll = out.scroll.settled();
        out
    }

    /// Equality after [`Self::settled`], without copying the whole page snapshot onto the
    /// paint path's stack.
    pub fn settled_eq(&self, other: &Self) -> bool {
        let Self {
            network,
            scroll,
            text,
            widgets,
            advanced,
            feedback,
            toast,
            extended,
            http_page,
            server_page,
            system_page,
            env,
            clock,
            chart,
            data,
            planner,
            records,
            list,
            scroll_demo,
            files,
        } = self;
        *network == other.network
            && scroll.settled() == other.scroll.settled()
            && *text == other.text
            && *widgets == other.widgets
            && *advanced == other.advanced
            && *feedback == other.feedback
            && *toast == other.toast
            && *extended == other.extended
            && *http_page == other.http_page
            && *server_page == other.server_page
            && *system_page == other.system_page
            && *env == other.env
            && *clock == other.clock
            && *chart == other.chart
            && *data == other.data
            && *planner == other.planner
            && *records == other.records
            && *list == other.list
            && *scroll_demo == other.scroll_demo
            && *files == other.files
    }
}

/// Carries the two canvas readings a snapshot cannot: the ground under a breath and a camera
/// frame's fingerprint.
pub struct PageContext<'a> {
    pub snapshot: &'a FrameSnapshot,
    pub screen: PaintScreen,
    pub ground: Option<Rgb>,
    pub frame: Option<u32>,
}

impl<'a> PageContext<'a> {
    pub const fn new(snapshot: &'a FrameSnapshot, screen: PaintScreen) -> Self {
        Self {
            snapshot,
            screen,
            ground: None,
            frame: None,
        }
    }

    /// Taken before the tree borrows the canvas; the fingerprint only when the page draws
    /// camera frames.
    pub fn capture(snapshot: &'a FrameSnapshot, ui: &Ui<'_, '_>, camera_frames: bool) -> Self {
        let canvas = ui.canvas();
        let mut ctx = Self::new(snapshot, ui.screen());
        ctx.ground = canvas.and_then(|canvas| canvas.ground());
        if camera_frames {
            ctx.frame = canvas.map(|canvas| frame_fingerprint(canvas.frame()));
        }
        ctx
    }
}

impl PageSnapshot {
    /// Whether `page` draws the same fields here and in `other`; records for other pages wait
    /// until they are shown. The scroll frame is the active page's, so it always compares.
    pub fn draws_eq(&self, page: PageId, other: &Self) -> bool {
        self.scroll == other.scroll
            && match page {
                PageId::Network => self.network == other.network,
                PageId::Http => self.http_page == other.http_page,
                PageId::Server => self.server_page == other.server_page,
                PageId::System => self.system_page == other.system_page,
                PageId::Env => self.env == other.env,
                PageId::Clock => self.clock == other.clock,
                PageId::Text => self.text == other.text,
                PageId::Widgets => self.widgets == other.widgets,
                PageId::Advanced => self.advanced == other.advanced,
                PageId::Feedback => self.feedback == other.feedback && self.toast == other.toast,
                PageId::Extended => self.extended == other.extended,
                PageId::Chart => self.chart == other.chart,
                PageId::Data => self.data == other.data,
                PageId::Planner => self.planner == other.planner,
                PageId::Records => self.records == other.records,
                PageId::List => self.list == other.list,
                PageId::Scroll => self.scroll_demo == other.scroll_demo,
                PageId::Files => self.files == other.files,
                _ => true,
            }
    }

    pub fn animating(&self, page: PageId) -> bool {
        self.scroll.moving
            || self.scroll.bar_active
            || match page {
                PageId::Widgets => self.widgets.spinning || self.widgets.marquee,
                PageId::Advanced => self.advanced.autoplay,
                PageId::Feedback => self.toast.open,
                PageId::Planner => self.planner.dialog.moving,
                PageId::Files => self.files.animating(),
                _ => false,
            }
    }
}
