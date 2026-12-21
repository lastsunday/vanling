//! The lighting page: where a glow may reach the glass, how it moves, and the panel backlight.

mod controller;

#[cfg(test)]
mod tests;

use iot_core::ui::panel::{GLYPH, TOUCH_MIN};
use iot_core::ui::text::{Fmt, format_u16};
use iot_core::ui::{Children, Each, Layout, NodeId, Row, Style, TextAlign, Ui, Widget};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, InputIntent, LightingControl, LightingIntent};
use crate::shared::model::{
    Command, DeviceState, Effects, GlassBreath, GlowPattern, GlowScope, trough,
};
use crate::shared::page::{self, Body, Caption, Scroller, Section, Title};
use crate::shared::snapshot::PageContext;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::grip::Grip;
use crate::shared::ui::widgets::Slider;
use crate::shared::ui::widgets::segmented::Segmented;

use super::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

const CONTENT_W: i16 = page::CONTENT_W;
const GAP: i16 = 6;
const LABEL_W: i16 = 6 * GLYPH as i16;
const VALUE_W: i16 = 6 * GLYPH as i16;
const SLIDER_W: i16 = CONTENT_W - LABEL_W - VALUE_W - 2 * GAP;
const ROW: i16 = 20;
const SLIDER_ROW: i16 = TOUCH_MIN as i16;
const PERIOD_STEP_MS: u16 = 45;

const _: () = assert!(LABEL_W + SLIDER_W + VALUE_W + 2 * GAP == CONTENT_W);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LightingBody {
    /// The finger working a slider, and the control it landed on.
    grip: Grip,
    /// A slider followed this finger, so the lift must not put it back at the press point.
    slid: bool,
}

pub type LightingPage = ScrollPage<LightingBody, 1>;

impl LightingBody {
    fn set(control: LightingControl, pct: u8, state: &mut DeviceState) {
        match control {
            LightingControl::Off => state.glow.scope = GlowScope::Off,
            LightingControl::Page => state.glow.scope = GlowScope::Page,
            LightingControl::All => state.glow.scope = GlowScope::Everywhere,
            LightingControl::PatternBreath => state.glow.breath.pattern = GlowPattern::Breath,
            LightingControl::PatternSteady => state.glow.breath.pattern = GlowPattern::Steady,
            LightingControl::PatternCycle => state.glow.breath.pattern = GlowPattern::Cycle,
            LightingControl::PatternAurora => state.glow.breath.pattern = GlowPattern::Aurora,
            LightingControl::PatternCandle => state.glow.breath.pattern = GlowPattern::Candle,
            LightingControl::PatternPulse => state.glow.breath.pattern = GlowPattern::Pulse,
            LightingControl::PatternHeartbeat => {
                state.glow.breath.pattern = GlowPattern::Heartbeat;
            }
            LightingControl::PatternLightning => {
                state.glow.breath.pattern = GlowPattern::Lightning;
            }
            LightingControl::PatternSparkle => state.glow.breath.pattern = GlowPattern::Sparkle,
            LightingControl::PatternStrobe => state.glow.breath.pattern = GlowPattern::Strobe,
            LightingControl::PatternPolice => state.glow.breath.pattern = GlowPattern::Police,
            LightingControl::PatternSos => state.glow.breath.pattern = GlowPattern::Sos,
            LightingControl::Period
            | LightingControl::Hue
            | LightingControl::Saturation
            | LightingControl::Peak
            | LightingControl::Backlight => {
                // A steady glow has no envelope, so the period keeps its value for the next mode.
                if control == LightingControl::Period
                    && state.glow.breath.pattern == GlowPattern::Steady
                {
                    return;
                }
                match control {
                    LightingControl::Period => state.glow.breath.period_ms = period_at(pct),
                    LightingControl::Hue => state.glow.breath.hue = hue_at(pct),
                    LightingControl::Saturation => {
                        state.glow.breath.saturation = saturation_at(pct)
                    }
                    LightingControl::Peak => {
                        state.glow.breath.max_value = peak_at(pct);
                        state.glow.breath.min_value = trough(state.glow.breath.max_value);
                    }
                    LightingControl::Backlight => state.backlight.set_pct(pct),
                    _ => {}
                }
            }
        }
    }
}

impl Service for LightingBody {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Lighting(intent) = intent else {
            return (None, Effects::NONE);
        };
        match *intent {
            LightingIntent::Press { id, control } => {
                self.grip.press(id, control.tag());
                self.slid = false;
            }
            LightingIntent::Slide { control, pct } => {
                if self.grip.any() {
                    Self::set(control, pct, state);
                    self.slid = true;
                }
            }
            LightingIntent::Tap { control, pct } => {
                if !self.slid {
                    Self::set(control, pct, state);
                }
                self.grip.clear();
                self.slid = false;
            }
            LightingIntent::Configure(config) => {
                state.glow.scope = config.scope;
                state.glow.breath.pattern = config.pattern;
                state.glow.breath.period_ms = config.period_ms;
                state.glow.breath.hue = config.hue;
                state.glow.breath.saturation =
                    config.saturation.unwrap_or(state.glow.breath.saturation);
                state.glow.breath.max_value = config.peak;
                state.glow.breath.min_value = trough(config.peak);
            }
            LightingIntent::LetGo => {
                self.grip.clear();
                self.slid = false;
            }
        }
        (None, Effects::NONE)
    }
}

impl LocalPage for LightingBody {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        controller::bind(op, &mut self.grip, layout)
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::Page)
    }
}

fn declare(ctx: &PageContext<'_>) -> impl Children {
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

fn scope_index(scope: GlowScope) -> u8 {
    match scope {
        GlowScope::Off => 0,
        GlowScope::Page => 1,
        GlowScope::Everywhere => 2,
    }
}

/// The three four-cell strips, in the order the page shows them.
const PATTERN_ROWS: [[GlowPattern; 4]; 3] = [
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
fn pattern_cell(pattern: GlowPattern, row: [GlowPattern; 4]) -> u8 {
    row.iter()
        .position(|&cell| cell == pattern)
        .map_or(row.len() as u8, |index| index as u8)
}

fn pattern_control(pattern: GlowPattern) -> LightingControl {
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

fn pattern_msg(pattern: GlowPattern) -> Msg {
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

fn note(pattern: GlowPattern, lang: Lang) -> &'static [u8] {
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

fn slider_row<'a, V: AsRef<[u8]> + 'a>(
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
                .width(SLIDER_W)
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
struct Muted<B> {
    run: B,
    style: Style,
    theme: Theme,
    muted: bool,
}

impl<B> Muted<B> {
    const fn new(run: B, style: Style, theme: Theme, muted: bool) -> Self {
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
fn number(number: u16, unit: &[u8]) -> Fmt<10> {
    let digits = format_u16(number);
    let mut buf = [0u8; 10];
    let len = digits.len();
    buf[..len].copy_from_slice(&digits);
    buf[len..len + unit.len()].copy_from_slice(unit);
    Fmt::from_run(&buf[..len + unit.len()])
}

fn period_at(pct: u8) -> u16 {
    GlassBreath::FASTEST_MS + u16::from(pct) * PERIOD_STEP_MS
}

fn hue_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}

fn saturation_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}

fn peak_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}

fn period_pct(ms: u16) -> u8 {
    ((ms.saturating_sub(GlassBreath::FASTEST_MS) / PERIOD_STEP_MS) as u8).min(100)
}

fn hue_pct(hue: u8) -> u8 {
    (u16::from(hue) * 100 / 255) as u8
}

fn saturation_pct(saturation: u8) -> u8 {
    (u16::from(saturation) * 100 / 255) as u8
}

fn peak_pct(peak: u8) -> u8 {
    (u16::from(peak) * 100 / 255) as u8
}
