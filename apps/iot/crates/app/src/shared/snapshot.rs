//! The frame snapshot: everything one frame of pages draws from, extracted together so the
//! render layer never borrows the state it paints.

use crate::shared::i18n::Lang;
use crate::shared::model::DeviceState;
use crate::shared::model::{
    AudioPhase, Backed, Backlight, GlassBreath, Glow, Health, MonthDay, NetworkView, ScrollBarMode,
    TimeOfDay,
};
use crate::shared::route::PageId;
use crate::shared::ui::widgets::EmptyTone;
use crate::shared::ui::widgets::keyboard::{FIELD_BYTES, Text};
use crate::shared::ui::widgets::list;
use crate::shared::ui::widgets::toast::Tone as ToastTone;
use crate::shared::ui::widgets::wheel::WheelViewData;
use iot_core::demand::EffectiveDemand;
use iot_core::drivers::input::{FingerLast, MAX_TRACKED_POINTS};
use iot_core::drivers::motion::{MotionCapabilities, MotionCounts, MotionSample};
use iot_core::drivers::network::{ApList, LinkStatus};
use iot_core::drivers::playback::{PlaybackPhase, Sound};
use iot_core::drivers::surface::MAX_LIGHTS;
use iot_core::light::Rgb;
use iot_core::ui::{MAX_SCROLL_AREAS, Rect, Screen, ThemeId, Ui};

/// What the Audio page draws: the phase driving the panel plus the envelope it should draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AudioSnapshot {
    pub phase: AudioPhase,
    pub envelope: iot_core::drivers::audio::AudioEnvelope,
    pub elapsed_ms: u32,
    /// How many times the capture's DMA had to be re-armed.
    pub restarts: u16,
    /// A-weighted sound level of the shown capture, in LSB, slow-tracked.
    pub dba_lsb: u16,
    /// Whether the capture part is answering, and why not when it is not.
    pub health: Health,
}

/// What the Speaker page draws: the phase, the sound a tap would play, the mute latch, and
/// the two tallies that make a busy finger visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaybackSnapshot {
    pub phase: PlaybackPhase,
    pub sound: Sound,
    pub muted: bool,
    pub plays: u16,
    pub dropped: u16,
    /// Whether the output is answering, and why not when it is not.
    pub health: Health,
}

impl DeviceState {
    pub(crate) fn audio_snapshot(&self) -> AudioSnapshot {
        let shown = match self.audio.phase {
            AudioPhase::Stopped => &self.audio.view.captured,
            AudioPhase::Recording | AudioPhase::Idle => &self.audio.view.live,
        };
        AudioSnapshot {
            phase: self.audio.phase,
            envelope: shown.envelope,
            elapsed_ms: shown.elapsed_ms,
            restarts: shown.restarts,
            dba_lsb: shown.dba_lsb,
            health: self.audio.health,
        }
    }

    pub(crate) fn playback_snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            phase: self.playback.phase,
            sound: self.playback.sound,
            muted: self.playback.muted,
            plays: self.playback.view.plays,
            dropped: self.playback.view.dropped,
            health: self.playback.health,
        }
    }
}

/// The breathing dimensions a light snapshot carries, zero outside breathing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BreathSnapshot {
    pub period_ms: u16,
    pub hue_period_ms: u16,
    pub hue_span: u8,
    pub group_len: u8,
    pub min_brightness: u8,
    pub max_brightness: u8,
    pub saturation: u8,
}

/// One light's `(mode, brightness, hue)` plus its breathing dimensions: mode `0` off,
/// `1` breathing, `2` solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightSnapshot {
    pub mode: u8,
    pub brightness: u8,
    pub hue: u8,
    pub breath: BreathSnapshot,
}

/// The touch-path counters and live points the debug overlay draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TouchSnapshot {
    pub taps: u8,
    pub presses: u8,
    pub long_presses: u8,
    pub ghost: u8,
    pub points: [Option<(u16, u16)>; MAX_TRACKED_POINTS],
    pub live_dir: [u8; MAX_TRACKED_POINTS],
    pub two_finger_runs: u8,
    pub frames: u16,
    pub finger: [FingerLast; MAX_TRACKED_POINTS],
    pub held_ms: u16,
    pub swipes: u8,
    pub last_swipe_dir: u8,
    pub last_swipe_dist: u16,
    pub last_gesture_origin: Option<(u16, u16)>,
    pub last_gesture_end: Option<(u16, u16)>,
    /// Last raw chip gesture id (`0x10` up / `0x14` left / `0x18` down / `0x1C` right on
    /// the FT5x06 family), `0` when none.
    pub chip_gesture_id: u8,
}

/// The most scroll regions one page may publish. The text page uses two.
pub const TEXT_AREAS: usize = 2;

/// How many lines the wrapped run may be pre-broken into: the sample paragraph at 24 px.
/// Every line is one declaration box, so this and [`MAX_NODES`] move together; a longer
/// paragraph truncates with `…` at this many lines.
pub const TEXT_LINES: usize = 25;

/// How many standing glyph rows the page draws.
pub const TEXT_ROWS: usize = 18;

/// One line of the wrapped run, as a byte range and the width it was broken to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextLine {
    pub start: u16,
    pub end: u16,
    pub width: u16,
}

/// What one scroll region publishes to the view: where it sits, what it shows, how far it
/// can go, how opaque its thumb is, and the two pieces that move with the offset besides the
/// box itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollAreaViewData {
    pub rect: Rect,
    /// The region's header line, whose reading includes the offset.
    pub header: Rect,
    /// The thumb's column beside the box.
    pub gutter: Rect,
    pub offset: i16,
    pub max: i16,
    /// The thumb's opacity; zero hides it.
    pub bar_alpha: u8,
}

impl ScrollAreaViewData {
    pub fn of(area: iot_core::ui::ScrollInfo, bar_alpha: u8) -> Self {
        let max = area.max();
        Self {
            rect: area.rect,
            header: Rect::default(),
            gutter: Rect::new(
                area.rect.right() + i32::from(crate::shared::ui::interaction::scroll::BAR),
                area.rect.y,
                i32::from(crate::shared::ui::interaction::scroll::BAR),
                area.rect.h,
            ),
            offset: area.offset,
            max,
            bar_alpha: if max > 0 { bar_alpha } else { 0 },
        }
    }

    /// [`Self::of`] with a header line above the box. The header's reading includes the
    /// offset, so its width takes the gutter beside it.
    pub fn with_header(
        area: iot_core::ui::ScrollInfo,
        bar_alpha: u8,
        header_px: i32,
        gutter_px: i32,
    ) -> Self {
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

/// A frame that is the previous one moved inside its scroll boxes: what each box shows and how
/// far its content went. A page answers `None` when anything else changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollShift {
    pub areas: [ScrollAreaViewData; MAX_SCROLL_AREAS],
    pub shift: [i16; MAX_SCROLL_AREAS],
    pub count: u8,
}

/// One page's pure scroll shift, when nothing but the offsets inside its boxes moved.
pub fn shift(prev: &FrameSnapshot, next: &FrameSnapshot) -> Option<ScrollShift> {
    if prev.page != next.page || prev.pages.settled() != next.pages.settled() {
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

/// The shown page's regions in one frame: where each one shows, how far it can go, and whether
/// one is still gliding. `Services::snapshot` fills it from the page it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollFrame {
    pub areas: [ScrollAreaViewData; MAX_SCROLL_AREAS],
    pub moving: bool,
    /// The bar mode the page asked for, before the content-fit clamp.
    pub mode: ScrollBarMode,
    /// Whether an auto bar is still holding or fading, which keeps the frame loop awake.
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
            // A declaration drawn before a page measured its regions still reads one slot per
            // region; the default must not be shorter than the widest page.
            count: MAX_SCROLL_AREAS as u8,
        }
    }
}

impl ScrollFrame {
    /// One page's regions, from the `Scroll` host a [`ScrollPage`](crate::services::ScrollPage)
    /// owns.
    pub fn of<const N: usize>(scroll: &crate::shared::ui::interaction::scroll::Scroll<N>) -> Self {
        Self::of_with(scroll, None)
    }

    /// [`Self::of`] with a page's own mode on top of the host's config.
    pub fn of_with<const N: usize>(
        scroll: &crate::shared::ui::interaction::scroll::Scroll<N>,
        mode: Option<ScrollBarMode>,
    ) -> Self {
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

    /// Sets the mode and whether an auto bar still has hold or fade left; only auto keeps the
    /// loop awake.
    pub fn with_bar(mut self, mode: ScrollBarMode, active: bool) -> Self {
        self.mode = mode;
        self.bar_active = mode == ScrollBarMode::Auto && active;
        self
    }

    pub fn views(&self) -> &[ScrollAreaViewData] {
        &self.areas[..usize::from(self.count)]
    }

    /// The first region: the box a page with one scroll host draws.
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

/// What the Text page publishes: the run pre-broken into lines, the glyph rows' widths, and
/// the coverage reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSnapshot {
    pub lines: [TextLine; TEXT_LINES],
    pub line_count: u8,
    pub rows: [u16; TEXT_ROWS],
    /// The coverage line's static reading: how many sample glyphs the face lacks, and whether
    /// every printable ASCII code is present. Computed once, because the face never changes.
    pub missing: u16,
    pub ascii: bool,
    /// The page's one selection, when a finger has made one.
    pub selection: Option<crate::shared::ui::foundation::selection::Selection>,
    /// Which region the selection belongs to: 0 the paragraph, 1 the glyph rows.
    pub active: u8,
}

/// What the Widgets page publishes: the controls' values and the phase of the spinner the page
/// owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WidgetsSnapshot {
    pub spinning: bool,
    /// Bits for the buttons and chips the page keeps selected: filled, outlined, bare, chip A,
    /// chip B.
    pub selected: u8,
    pub switch: bool,
    pub check: bool,
    pub radio: u8,
    pub slider: u8,
    pub focus: bool,
    pub choice: u8,
    pub tile: bool,
    /// The composition demos: which group button is picked, the split button's two halves,
    /// the toggle strip's bits, and whether the floating action is in its second state.
    pub group: u8,
    pub split: u8,
    pub toggle: u16,
    pub fab: bool,
    /// The marquee's own switch and how far its line has travelled, in panel pixels.
    pub marquee: bool,
    pub marquee_offset: u16,
    /// The control under the finger, by tag; zero when none.
    pub pressed: u16,
    pub spinner: u8,
    /// What the focused field holds, and the keys' own shift and layer state.
    pub text: Text<FIELD_BYTES>,
}

/// What the Advanced page publishes: the navigation and composed picks, and the pager's index
/// plus the live drag the finger is making.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AdvancedSnapshot {
    pub nav: u8,
    pub tab: u8,
    pub segment: u8,
    pub step: u8,
    pub open: bool,
    pub action: bool,
    /// The page strip's current page.
    pub page: u8,
    /// The card the pager centres.
    pub pager: u8,
    /// The finger's live horizontal travel, in panel pixels.
    pub drag: i16,
    /// The carousel's own card, its live drag, and whether it is turning itself.
    pub carousel: u8,
    pub carousel_drag: i16,
    pub autoplay: bool,
    /// How far the carousel's dwell has run, in whole percent.
    pub progress: u8,
}

/// What the Planner page publishes: the month on show, the day and hour picked, the rating,
/// the colour the picker holds, and the picker dialog when one is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannerSnapshot {
    pub date: MonthDay,
    pub time: TimeOfDay,
    pub rating: u8,
    pub hue: u8,
    pub sat: u8,
    pub val: u8,
    /// The inline hour wheel.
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

/// What the Records page publishes: the tree row, the timeline entry and the heatmap cell the
/// finger picked, plus the reorder list's order and its lifted row. `open` holds one bit per
/// sample tree row, so a branch keeps its state across frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordsSnapshot {
    pub tree: Option<u8>,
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

/// What the Feedback page publishes: the three notices the finger can take down or raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FeedbackSnapshot {
    pub banner: bool,
    pub skeleton: bool,
    pub overlay: bool,
}

/// The one notice the toast host shows, and the tags its box and action answer.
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

/// What the Extended page publishes: the field draft, the chips, and the keypad's last key.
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

/// What the Chart page publishes: the bar and line columns the finger picked, and the dial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChartSnapshot {
    pub column: Option<u8>,
    pub gauge: u8,
    pub line: Option<u8>,
    pub area: Option<u8>,
}

/// What the Data page publishes: the marks' picks, the row that slid, and the overlay latches.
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
    /// The trigger's bottom edge in panel pixels: where the menu hangs.
    pub menu_anchor: i16,
    /// The context menu's latch, anchor, and the row it last picked.
    pub context_open: bool,
    pub context_anchor: i16,
    pub context_item: u8,
}

/// What the Scroll demo publishes: the bar mode its own switch picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollDemoSnapshot {
    pub mode: ScrollBarMode,
}

/// What the List page publishes: the list's finger state and the stub data behind its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListSnapshot {
    pub view: list::ListViewData,
    /// The stub data the painter rebuilds its rows from: the loaded prefix and the deletions.
    pub loaded: u16,
    pub removed: u64,
}

/// What each page publishes beyond the state it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageSnapshot {
    pub network: NetworkView,
    /// The shown page's regions, chosen by `Services::snapshot`.
    pub scroll: ScrollFrame,
    pub text: TextSnapshot,
    pub widgets: WidgetsSnapshot,
    pub advanced: AdvancedSnapshot,
    pub feedback: FeedbackSnapshot,
    pub toast: ToastSnapshot,
    pub extended: ExtendedSnapshot,
    pub chart: ChartSnapshot,
    pub data: DataSnapshot,
    pub planner: PlannerSnapshot,
    pub records: RecordsSnapshot,
    pub list: ListSnapshot,
    pub scroll_demo: ScrollDemoSnapshot,
}

impl PageSnapshot {
    /// The same records with every offset zeroed and every glide flag cleared, so two frames
    /// that compare equal here differ only in where their boxes are scrolled to.
    pub fn settled(&self) -> Self {
        let mut out = *self;
        out.scroll = out.scroll.settled();
        out
    }
}

/// One frame's drawing data, extracted from the state so a renderer holds no reference into
/// it. `demand` stays because the screen gates repaint and camera cadence on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameSnapshot {
    pub touch: TouchSnapshot,
    pub demand: EffectiveDemand,
    pub lights: [LightSnapshot; MAX_LIGHTS],
    /// The breath the glass should draw: the alarm's, else the page's own, else none.
    pub glass_breath: Option<GlassBreath>,
    /// The panel's backlight, independent of the breath above.
    pub backlight: Backlight,
    /// Where the breathing glass is allowed to appear, and the breath it draws.
    pub glow: Glow,
    pub page: PageId,
    /// What the board wired, for pages that list or gate on it.
    pub backed: Backed,
    /// The words the page prints.
    pub lang: Lang,
    pub theme: ThemeId,
    /// The page wants the light and the backlight held still for as long as it is up.
    pub steady: bool,
    pub link: LinkStatus,
    pub mac: Option<[u8; 6]>,
    pub aps: Option<ApList>,
    pub pages: PageSnapshot,
    pub motion: Option<MotionSample>,
    pub motion_counts: MotionCounts,
    pub motion_caps: MotionCapabilities,
    pub audio: AudioSnapshot,
    pub playback: PlaybackSnapshot,
    /// What the last copy put on the device's clipboard; empty until a field copies.
    pub clipboard: crate::shared::model::Clipboard,
}

/// What a page's value tree is declared from: the frame, the screen it draws on, and the two
/// canvas readings a snapshot cannot carry — the ground under a breath and a camera frame's
/// fingerprint.
pub struct PageContext<'a> {
    pub snapshot: &'a FrameSnapshot,
    pub screen: Screen,
    pub ground: Option<Rgb>,
    pub frame: Option<u32>,
}

impl<'a> PageContext<'a> {
    pub const fn new(snapshot: &'a FrameSnapshot, screen: Screen) -> Self {
        Self {
            snapshot,
            screen,
            ground: None,
            frame: None,
        }
    }

    /// Reads the canvas once, before the page's tree borrows it mutably. The frame
    /// fingerprint is only taken when the page draws camera frames.
    pub(crate) fn capture(
        snapshot: &'a FrameSnapshot,
        ui: &Ui<'_, '_>,
        camera_frames: bool,
    ) -> Self {
        let canvas = ui.canvas();
        let mut ctx = Self::new(snapshot, ui.screen());
        ctx.ground = canvas.and_then(|canvas| canvas.ground());
        if camera_frames {
            ctx.frame = canvas.map(|canvas| iot_core::ui::text::frame_fingerprint(canvas.frame()));
        }
        ctx
    }
}

impl FrameSnapshot {
    /// Whether the shown page has motion of its own to advance, which keeps the loop awake
    /// between snapshots.
    pub fn animating(&self) -> bool {
        self.pages.scroll.moving
            || self.pages.scroll.bar_active
            || match self.page {
                PageId::Widgets => self.pages.widgets.spinning || self.pages.widgets.marquee,
                PageId::Advanced => self.pages.advanced.autoplay,
                PageId::Feedback => self.pages.toast.open,
                PageId::Planner => self.pages.planner.dialog.moving,
                _ => false,
            }
    }
}
