//! The Lighting page: where a glow may reach the glass, how it moves, and the panel backlight.

pub use crate::ui::panel::{GLYPH, TOUCH_MIN};
pub use crate::ui::text::{Fmt, format_u16};
pub use crate::ui::{Children, Each, Layout, NodeId, Row, Style, TextAlign, Ui, Widget};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::{BusinessIntent, InputIntent, LightingControl};
pub use crate::shared::model::{DeviceState, GlassBreath, GlowPattern, GlowScope};
pub use crate::shared::page::{self, Body, Caption, Scroller, Section, Title};
pub use crate::shared::snapshot::PageContext;
pub use crate::shared::ui::foundation::state::State;
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::foundation::theme::Theme;
pub use crate::shared::ui::interaction::grip::Grip;
pub use crate::shared::ui::widgets::Slider;
pub use crate::shared::ui::widgets::segmented::Segmented;

pub use crate::shared::pages::layer::Service;
pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage};

pub const GAP: i16 = 6;
pub const LABEL_W: i16 = 6 * GLYPH as i16;
pub const VALUE_W: i16 = 6 * GLYPH as i16;
pub const ROW: i16 = 20;
pub const SLIDER_ROW: i16 = TOUCH_MIN as i16;
pub const PERIOD_STEP_MS: u16 = 45;

pub const fn slider_width(width: i16) -> i16 {
    width - LABEL_W - VALUE_W - 2 * GAP
}

pub const CONTENT_W: i16 = page::CONTENT_W;
pub const SLIDER_W: i16 = slider_width(CONTENT_W);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LightingBody {
    /// The finger working a slider, and the control it landed on.
    pub grip: Grip,
    /// A slider followed this finger, so the lift must not put it back at the press point.
    pub slid: bool,
}

pub type LightingPage = ScrollPage<LightingBody, 1>;

impl Service for LightingBody {}

impl LocalPage for LightingBody {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        super::controller::bind(op, &mut self.grip, &mut self.slid, layout)
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::Page)
    }
}

pub fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let t = move |msg: Msg| msg.bytes(lang);
    let theme = page::theme(snapshot);
    let breath = snapshot.glow.breath;
    let backlight = snapshot.backlight;
    let steady = breath.pattern == GlowPattern::Steady;
    Body((
        Title(t(Msg::PageLighting)),
        Scroller::new(
            snapshot.pages.scroll.first(),
            (
                Section::new(t(Msg::SectionGlow)),
                Segmented::new(
                    [t(Msg::ScopeOff), t(Msg::ScopePage), t(Msg::ScopeAll)],
                    [
                        LightingControl::Off.tag(),
                        LightingControl::Page.tag(),
                        LightingControl::All.tag(),
                    ],
                    scope_index(snapshot.glow.scope),
                ),
                Each::new(PATTERN_ROWS, move |row: [GlowPattern; 4]| {
                    Segmented::new(
                        row.map(|pattern| t(pattern_msg(pattern))),
                        row.map(|pattern| pattern_control(pattern).tag()),
                        pattern_cell(breath.pattern, row),
                    )
                    .height(ROW)
                }),
                slider_row(
                    t(Msg::Period),
                    number(breath.period_ms, b"MS"),
                    LightingControl::Period,
                    period_pct(breath.period_ms),
                    steady,
                    theme,
                ),
                slider_row(
                    t(Msg::Hue),
                    number(u16::from(breath.hue), b""),
                    LightingControl::Hue,
                    hue_pct(breath.hue),
                    false,
                    theme,
                ),
                slider_row(
                    t(Msg::Saturation),
                    number(u16::from(breath.saturation), b""),
                    LightingControl::Saturation,
                    saturation_pct(breath.saturation),
                    false,
                    theme,
                ),
                slider_row(
                    t(Msg::Peak),
                    number(u16::from(breath.max_value), b""),
                    LightingControl::Peak,
                    peak_pct(breath.max_value),
                    false,
                    theme,
                ),
                Caption::new(note(breath.pattern, lang)),
                Section::new(t(Msg::SectionBacklight)),
                slider_row(
                    t(Msg::Backlight),
                    number(u16::from(backlight.pct()), b"%"),
                    LightingControl::Backlight,
                    backlight.pct(),
                    false,
                    theme,
                ),
            ),
        ),
    ))
}

pub fn scope_index(scope: GlowScope) -> u8 {
    match scope {
        GlowScope::Off => 0,
        GlowScope::Page => 1,
        GlowScope::Everywhere => 2,
    }
}

/// The three four-cell strips, in the order the page shows them.
pub const PATTERN_ROWS: [[GlowPattern; 4]; 3] = [
    [
        GlowPattern::Steady,
        GlowPattern::Breath,
        GlowPattern::Cycle,
        GlowPattern::Aurora,
    ],
    [
        GlowPattern::Candle,
        GlowPattern::Pulse,
        GlowPattern::Heartbeat,
        GlowPattern::Lightning,
    ],
    [
        GlowPattern::Sparkle,
        GlowPattern::Strobe,
        GlowPattern::Police,
        GlowPattern::Sos,
    ],
];

/// The cell of `row` that `pattern` lights, or `row.len()` when it lives in another strip.
pub fn pattern_cell(pattern: GlowPattern, row: [GlowPattern; 4]) -> u8 {
    row.iter()
        .position(|&cell| cell == pattern)
        .map_or(row.len() as u8, |index| index as u8)
}

pub fn pattern_control(pattern: GlowPattern) -> LightingControl {
    match pattern {
        GlowPattern::Steady => LightingControl::PatternSteady,
        GlowPattern::Breath => LightingControl::PatternBreath,
        GlowPattern::Cycle => LightingControl::PatternCycle,
        GlowPattern::Aurora => LightingControl::PatternAurora,
        GlowPattern::Candle => LightingControl::PatternCandle,
        GlowPattern::Pulse => LightingControl::PatternPulse,
        GlowPattern::Heartbeat => LightingControl::PatternHeartbeat,
        GlowPattern::Lightning => LightingControl::PatternLightning,
        GlowPattern::Sparkle => LightingControl::PatternSparkle,
        GlowPattern::Strobe => LightingControl::PatternStrobe,
        GlowPattern::Police => LightingControl::PatternPolice,
        GlowPattern::Sos => LightingControl::PatternSos,
    }
}

pub fn pattern_msg(pattern: GlowPattern) -> Msg {
    match pattern {
        GlowPattern::Steady => Msg::PatternSteady,
        GlowPattern::Breath => Msg::PatternBreath,
        GlowPattern::Cycle => Msg::PatternCycle,
        GlowPattern::Aurora => Msg::PatternAurora,
        GlowPattern::Candle => Msg::PatternCandle,
        GlowPattern::Pulse => Msg::PatternPulse,
        GlowPattern::Heartbeat => Msg::PatternHeartbeat,
        GlowPattern::Lightning => Msg::PatternLightning,
        GlowPattern::Sparkle => Msg::PatternSparkle,
        GlowPattern::Strobe => Msg::PatternStrobe,
        GlowPattern::Police => Msg::PatternPolice,
        GlowPattern::Sos => Msg::PatternSos,
    }
}

pub fn note(pattern: GlowPattern, lang: Lang) -> &'static [u8] {
    match pattern {
        GlowPattern::Breath => Msg::PeakNote.bytes(lang),
        GlowPattern::Steady => Msg::SteadyNote.bytes(lang),
        GlowPattern::Cycle => Msg::CycleNote.bytes(lang),
        GlowPattern::Aurora => Msg::AuroraNote.bytes(lang),
        GlowPattern::Candle => Msg::CandleNote.bytes(lang),
        GlowPattern::Pulse => Msg::PulseNote.bytes(lang),
        GlowPattern::Heartbeat => Msg::HeartbeatNote.bytes(lang),
        GlowPattern::Lightning => Msg::LightningNote.bytes(lang),
        GlowPattern::Sparkle => Msg::SparkleNote.bytes(lang),
        GlowPattern::Strobe => Msg::StrobeNote.bytes(lang),
        GlowPattern::Police => Msg::PoliceNote.bytes(lang),
        GlowPattern::Sos => Msg::SosNote.bytes(lang),
    }
}

pub fn slider_row<'a, V: AsRef<[u8]> + 'a>(
    label: &'a [u8],
    value: V,
    control: LightingControl,
    pct: u8,
    disabled: bool,
    theme: Theme,
) -> impl Widget + 'a {
    let style = |width: i16| Style::new().width(width).nowrap();
    Row::new(
        Style::new().height(SLIDER_ROW).gap(GAP).middle(),
        (
            Muted::new(label, style(LABEL_W), theme, disabled),
            Slider::new(pct)
                .width_from(slider_width)
                .tag(control.tag())
                .state(if disabled {
                    State::DISABLED
                } else {
                    State::NONE
                }),
            Muted::new(
                value,
                style(VALUE_W).text_align(TextAlign::End),
                theme,
                disabled,
            ),
        ),
    )
}

/// A label that takes the muted palette only when its row is disabled; the colour is
/// interned where the text is built, not where the tree is declared.
pub struct Muted<B> {
    pub run: B,
    pub style: Style,
    pub theme: Theme,
    pub muted: bool,
}

impl<B> Muted<B> {
    pub const fn new(run: B, style: Style, theme: Theme, muted: bool) -> Self {
        Self {
            run,
            style,
            theme,
            muted,
        }
    }
}

impl<B: AsRef<[u8]>> Widget for Muted<B> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let style = if self.muted {
            self.style.color(ui.color(self.theme.muted))
        } else {
            self.style
        };
        ui.text(self.run.as_ref(), style)
    }
}

/// `number` with `unit` after it, owned so the page's tree borrows only its snapshot.
pub fn number(number: u16, unit: &[u8]) -> Fmt<10> {
    let digits = format_u16(number);
    let mut buf = [0u8; 10];
    let len = digits.len();
    buf[..len].copy_from_slice(&digits);
    buf[len..len + unit.len()].copy_from_slice(unit);
    Fmt::from_run(&buf[..len + unit.len()])
}

pub fn period_pct(ms: u16) -> u8 {
    ((ms.saturating_sub(GlassBreath::FASTEST_MS) / PERIOD_STEP_MS) as u8).min(100)
}

pub fn hue_pct(hue: u8) -> u8 {
    (u16::from(hue) * 100 / 255) as u8
}

pub fn saturation_pct(saturation: u8) -> u8 {
    (u16::from(saturation) * 100 / 255) as u8
}

pub fn peak_pct(peak: u8) -> u8 {
    (u16::from(peak) * 100 / 255) as u8
}
