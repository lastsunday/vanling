//! The RGB page: the one page that edits a lamp surface's own light, per lamp slot.

pub use crate::ui::panel::{GLYPH, TOUCH_MIN};
pub use crate::ui::text::{Fmt, format_u16};
pub use crate::ui::{Children, Each, Layout, NodeId, Row, Style, TextAlign, Ui, Widget};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::{BusinessIntent, InputIntent};
pub use crate::shared::model::{DeviceState, GlowPattern};
pub use crate::shared::page::{self, Body, Scroller, Section, Title};
pub use crate::shared::snapshot::{LightSnapshot, PageContext};
pub use crate::shared::ui::foundation::state::State;
pub use crate::shared::ui::foundation::theme::Theme;
pub use crate::shared::ui::interaction::grip::Grip;
pub use crate::shared::ui::widgets::Slider;
pub use crate::shared::ui::widgets::segmented::Segmented;

pub use crate::shared::pages::layer::Service;
pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage};

use crate::light::{Effect, MODE_BREATH, MODE_OFF, MODE_SOLID};
use crate::shared::model::{LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::pages::lighting::page::{
    GAP, LABEL_W, Muted, PATTERN_ROWS, ROW, SLIDER_ROW, VALUE_W, hue_pct, number, pattern_cell,
    pattern_msg, period_pct, saturation_pct, slider_width,
};

pub const LAMP_TAG_STRIDE: u16 = 32;

/// One control on a lamp slot; the raw tag carries the slot beside this discriminant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum LampControl {
    Off = 1,
    Solid,
    Breath,
    Brightness,
    Hue,
    Saturation,
    Period,
    PatternSteady = 10,
    PatternBreath,
    PatternCycle,
    PatternAurora,
    PatternCandle,
    PatternPulse,
    PatternHeartbeat,
    PatternLightning,
    PatternSparkle,
    PatternStrobe,
    PatternPolice,
    PatternSos,
}

impl LampControl {
    pub const fn slider(self) -> bool {
        matches!(
            self,
            Self::Brightness | Self::Hue | Self::Saturation | Self::Period
        )
    }

    pub const fn from_base(base: u16) -> Option<Self> {
        Some(match base {
            1 => Self::Off,
            2 => Self::Solid,
            3 => Self::Breath,
            4 => Self::Brightness,
            5 => Self::Hue,
            6 => Self::Saturation,
            7 => Self::Period,
            10 => Self::PatternSteady,
            11 => Self::PatternBreath,
            12 => Self::PatternCycle,
            13 => Self::PatternAurora,
            14 => Self::PatternCandle,
            15 => Self::PatternPulse,
            16 => Self::PatternHeartbeat,
            17 => Self::PatternLightning,
            18 => Self::PatternSparkle,
            19 => Self::PatternStrobe,
            20 => Self::PatternPolice,
            21 => Self::PatternSos,
            _ => return None,
        })
    }
}

pub const fn tag(instance: u8, control: LampControl) -> u16 {
    instance as u16 * LAMP_TAG_STRIDE + control as u16
}

pub fn split_tag(raw: u16) -> Option<(u8, LampControl)> {
    let instance = raw / LAMP_TAG_STRIDE;
    if instance >= MAX_LIGHTS as u16 {
        return None;
    }
    let control = LampControl::from_base(raw % LAMP_TAG_STRIDE)?;
    Some((instance as u8, control))
}

pub fn pattern_control(pattern: GlowPattern) -> LampControl {
    match pattern {
        GlowPattern::Steady => LampControl::PatternSteady,
        GlowPattern::Breath => LampControl::PatternBreath,
        GlowPattern::Cycle => LampControl::PatternCycle,
        GlowPattern::Aurora => LampControl::PatternAurora,
        GlowPattern::Candle => LampControl::PatternCandle,
        GlowPattern::Pulse => LampControl::PatternPulse,
        GlowPattern::Heartbeat => LampControl::PatternHeartbeat,
        GlowPattern::Lightning => LampControl::PatternLightning,
        GlowPattern::Sparkle => LampControl::PatternSparkle,
        GlowPattern::Strobe => LampControl::PatternStrobe,
        GlowPattern::Police => LampControl::PatternPolice,
        GlowPattern::Sos => LampControl::PatternSos,
    }
}

pub fn pattern_of(control: LampControl) -> Option<GlowPattern> {
    Some(match control {
        LampControl::PatternSteady => GlowPattern::Steady,
        LampControl::PatternBreath => GlowPattern::Breath,
        LampControl::PatternCycle => GlowPattern::Cycle,
        LampControl::PatternAurora => GlowPattern::Aurora,
        LampControl::PatternCandle => GlowPattern::Candle,
        LampControl::PatternPulse => GlowPattern::Pulse,
        LampControl::PatternHeartbeat => GlowPattern::Heartbeat,
        LampControl::PatternLightning => GlowPattern::Lightning,
        LampControl::PatternSparkle => GlowPattern::Sparkle,
        LampControl::PatternStrobe => GlowPattern::Strobe,
        LampControl::PatternPolice => GlowPattern::Police,
        LampControl::PatternSos => GlowPattern::Sos,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RgbBody {
    /// The finger working a slider, and the control it landed on.
    pub grip: Grip,
    /// A slider followed this finger, so the lift must not put it back at the press point.
    pub slid: bool,
}

pub type RgbPage = ScrollPage<RgbBody, 1>;

impl Service for RgbBody {}

impl LocalPage for RgbBody {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        super::controller::bind(op, &mut self.grip, &mut self.slid, layout, state)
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
    let roles = snapshot.surface_roles;
    let lights = snapshot.lights;
    Body((
        Title(t(Msg::PageRgb)),
        Scroller::new(
            snapshot.pages.scroll.first(),
            Each::new(0u8..MAX_LIGHTS as u8, move |instance| {
                let index = usize::from(instance);
                (roles[index] == SurfaceRole::Lamp)
                    .then(|| lamp_block(instance, lights[index], lang, theme))
            }),
        ),
    ))
}

fn lamp_block(instance: u8, light: LightSnapshot, lang: Lang, theme: Theme) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let breath = light.mode == MODE_BREATH;
    let on = light.mode != MODE_OFF;
    let effect = Effect::from_code(light.effect).unwrap_or(Effect::Breath);
    let period = if breath && light.breath.period_ms > 0 {
        light.breath.period_ms
    } else {
        LightState::DEFAULT_PERIOD_MS as u16
    };
    let mode = match light.mode {
        MODE_OFF => 0,
        MODE_SOLID => 1,
        _ => 2,
    };
    (
        Section::new(t(Msg::SectionLamp)),
        Segmented::new(
            [t(Msg::Off), t(Msg::PatternSteady), t(Msg::PatternBreath)],
            [
                tag(instance, LampControl::Off),
                tag(instance, LampControl::Solid),
                tag(instance, LampControl::Breath),
            ],
            mode,
        ),
        Each::new(PATTERN_ROWS, move |row: [GlowPattern; 4]| {
            let selected = if breath {
                pattern_cell(effect, row)
            } else {
                row.len() as u8
            };
            Segmented::new(
                row.map(|pattern| t(pattern_msg(pattern))),
                row.map(|pattern| tag(instance, pattern_control(pattern))),
                selected,
            )
            .height(ROW)
        }),
        slider_row(
            t(Msg::Brightness),
            number(u16::from(light.brightness), b""),
            tag(instance, LampControl::Brightness),
            value_pct(light.brightness),
            false,
            theme,
        ),
        slider_row(
            t(Msg::Hue),
            number(u16::from(light.hue), b""),
            tag(instance, LampControl::Hue),
            hue_pct(light.hue),
            !on,
            theme,
        ),
        slider_row(
            t(Msg::Saturation),
            number(u16::from(light.saturation), b""),
            tag(instance, LampControl::Saturation),
            saturation_pct(light.saturation),
            !on,
            theme,
        ),
        slider_row(
            t(Msg::Period),
            number(period, b"MS"),
            tag(instance, LampControl::Period),
            period_pct(period),
            !breath,
            theme,
        ),
    )
}

pub fn value_pct(value: u8) -> u8 {
    (u16::from(value) * 100 / 255) as u8
}

pub fn value_at(pct: u8) -> u8 {
    (u16::from(pct.min(100)) * 255 / 100) as u8
}

fn slider_row<'a, V: AsRef<[u8]> + 'a>(
    label: &'a [u8],
    value: V,
    tag: u16,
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
                .tag(tag)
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

const _: () = {
    let _ = format_u16;
    let _ = TOUCH_MIN;
    let _ = GLYPH;
};
