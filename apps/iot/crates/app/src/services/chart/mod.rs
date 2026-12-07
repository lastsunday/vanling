//! The chart gallery: bars, lines, slices and the audio shapes, with the small meters beside
//! them.

#[cfg(test)]
mod tests;

use iot_core::ui::Children;

use crate::shared::i18n::Msg;
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, Caption, Scaffold, Section};
use crate::shared::snapshot::{ChartSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::widgets::chart;
use crate::shared::ui::widgets::gauge;
use crate::shared::ui::widgets::{
    AreaChart, AudioLevel, BatteryIndicator, Chart, Clock, Compass, Gauge, Legend, LineChart,
    PieChart, ProgressRing, SignalBars, Sparkline, Spectrum, Waveform,
};

use super::{LocalPage, Service};

const BARS: [u8; 6] = [30, 55, 20, 80, 45, 65];
const WAVE: [i8; 12] = [0, 24, -32, 48, -16, 12, -40, 30, 0, -20, 36, -8];
const BINS: [u8; 8] = [20, 40, 70, 90, 60, 35, 50, 25];
const PIE: [u8; 3] = [2, 3, 5];

/// The page's own picks; the bar and the dial carry their families' tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Line = 1,
    Area,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Line, Self::Area];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartBody {
    view: ChartSnapshot,
}

pub type ChartPage = crate::services::ScrollPage<ChartBody, 1>;

impl Default for ChartBody {
    fn default() -> Self {
        Self {
            view: ChartSnapshot {
                gauge: BARS[0],
                ..ChartSnapshot::default()
            },
        }
    }
}

impl ChartBody {
    fn tap(&mut self, tag: u16, value: u16) {
        match tag {
            chart::TAG if usize::from(value) < BARS.len() => {
                let column = u8::try_from(value).unwrap_or(0);
                self.view.column = Some(column);
                self.view.gauge = BARS[usize::from(column)];
            }
            gauge::TAG => {
                self.view.gauge = if self.view.gauge >= 100 {
                    0
                } else {
                    (self.view.gauge + 25).min(100)
                };
            }
            _ if tag == Action::Line.tag() && usize::from(value) < BINS.len() => {
                self.view.line = Some(u8::try_from(value).unwrap_or(0));
            }
            _ if tag == Action::Area.tag() && usize::from(value) < BINS.len() => {
                self.view.area = Some(u8::try_from(value).unwrap_or(0));
            }
            _ => {}
        }
    }
}

impl Service for ChartBody {}

impl LocalPage for ChartBody {
    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        self.tap(tag, value);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.chart = self.view;
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.chart;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let theme = page::theme(snapshot);
        Scaffold::new(
            t(Msg::ChartTitle),
            snapshot.pages.scroll.first(),
            (
                (
                    Section::new(t(Msg::SectionCharts)),
                    Caption::new(t(Msg::CapChart)),
                    Chart::new(&BARS).selected(w.column).width(CONTENT_W),
                    Caption::new(t(Msg::CapGauge)),
                    Gauge::new(w.gauge).width(CONTENT_W),
                    Caption::new(t(Msg::CapRing)),
                    ProgressRing::new(w.gauge).size(56),
                    Caption::new(t(Msg::CapSparkline)),
                    Sparkline::new(&BARS).width(CONTENT_W),
                    Caption::new(t(Msg::CapLine)),
                    LineChart::new(&BINS)
                        .selected(w.line)
                        .tag(Action::Line.tag())
                        .width(CONTENT_W),
                    Caption::new(t(Msg::CapArea)),
                    AreaChart::new(&BINS)
                        .selected(w.area)
                        .tag(Action::Area.tag())
                        .width(CONTENT_W),
                    Caption::new(t(Msg::CapPie)),
                    PieChart::new(&PIE).width(CONTENT_W),
                ),
                (
                    Section::new(t(Msg::SectionAudio)),
                    Caption::new(t(Msg::CapWaveform)),
                    Waveform::new(&WAVE).width(CONTENT_W),
                    Caption::new(t(Msg::CapSpectrum)),
                    Spectrum::new(&BINS).width(CONTENT_W),
                ),
                (
                    Section::new(t(Msg::SectionMeters)),
                    Caption::new(t(Msg::CapLegend)),
                    Legend::new([
                        (t(Msg::CapCompass), theme.accent),
                        (t(Msg::CapSignal), theme.success),
                    ])
                    .width(CONTENT_W),
                    Caption::new(t(Msg::CapCompass)),
                    Compass::new(45),
                    Caption::new(t(Msg::CapSignal)),
                    SignalBars::new(3, 4).size(120, 24),
                    Caption::new(t(Msg::CapBattery)),
                    BatteryIndicator::new(72).size(120, 24),
                    Caption::new(t(Msg::CapAudioLevel)),
                    AudioLevel::new(60).width(CONTENT_W),
                    Caption::new(t(Msg::CapClock)),
                    Clock::new(10, 20, 30).size(64),
                ),
            ),
        )
    }
}
