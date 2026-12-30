//! Environment readings, grouped by physical slot. Missing-slot rows are local view state,
//! off by default, so absent addresses stay hidden unless the user asks to see them.

use alloc::format;
use alloc::string::{String, ToString};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::{
    DeviceState, SENSOR_ABSENT, SENSOR_BMP180, SENSOR_DHT12, SENSOR_FAULT, SENSOR_INVALID,
    SENSOR_PCF8591, SENSOR_READY, SensorEntry,
};
use crate::shared::page::{self, Body, RUN, Scroller, Section, Title};
use crate::shared::pages::layer::REPAINT_FLOOR_MS;
use crate::shared::snapshot::{EnvSnapshot, FrameSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::widgets::Button;
use crate::ui::{Children, Each, Row, Style, Text};

use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

const TEMPERATURE_SLOTS: [(u8, u8); 3] = [
    (SENSOR_BMP180, 0x77),
    (SENSOR_BMP180, 0x76),
    (SENSOR_DHT12, 0x5C),
];
const HUMIDITY_SLOTS: [(u8, u8); 1] = [(SENSOR_DHT12, 0x5C)];
const PRESSURE_SLOTS: [(u8, u8); 2] = [(SENSOR_BMP180, 0x77), (SENSOR_BMP180, 0x76)];
const ADC_SLOTS: [(u8, u8); 8] = [
    (SENSOR_PCF8591, 0x48),
    (SENSOR_PCF8591, 0x49),
    (SENSOR_PCF8591, 0x4A),
    (SENSOR_PCF8591, 0x4B),
    (SENSOR_PCF8591, 0x4C),
    (SENSOR_PCF8591, 0x4D),
    (SENSOR_PCF8591, 0x4E),
    (SENSOR_PCF8591, 0x4F),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvBody {
    pub show_missing: bool,
}

impl Service for EnvBody {}

pub type EnvPage = ScrollPage<EnvBody, 1>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    ShowMissing = 1,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::ShowMissing];

    fn tag(self) -> u16 {
        self as u16
    }
}

fn tenths(value: i32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    format!("{sign}{}.{}", magnitude / 10, magnitude % 10)
}

fn name(kind: u8) -> &'static str {
    match kind {
        SENSOR_BMP180 => "BMP180",
        SENSOR_DHT12 => "DHT12",
        SENSOR_PCF8591 => "PCF8591",
        _ => "SENSOR",
    }
}

fn source(kind: u8, address: u8) -> String {
    format!("{} 0x{:02X}", name(kind), address)
}

fn state(entry: Option<SensorEntry>, value: Option<String>, lang: Lang) -> String {
    match entry {
        None => Msg::EnvNoHardware.text(lang).to_string(),
        Some(entry) => match entry.state() {
            SENSOR_ABSENT => Msg::EnvNoHardware.text(lang).to_string(),
            SENSOR_FAULT => format!("! {}", Msg::EnvNoData.text(lang)),
            SENSOR_INVALID => format!("! {}", Msg::EnvInvalid.text(lang)),
            SENSOR_READY => value.unwrap_or_else(|| format!("! {}", Msg::EnvNoData.text(lang))),
            _ => format!("! {}", Msg::EnvInvalid.text(lang)),
        },
    }
}

fn slot_row(
    snapshot: &FrameSnapshot,
    kind: u8,
    address: u8,
    lang: Lang,
    value: fn(Option<SensorEntry>, Lang) -> String,
) -> Option<impl Children> {
    let entry = snapshot
        .sensors
        .env_entry(kind, address)
        .filter(|entry| entry.state() != SENSOR_ABSENT);
    if entry.is_none() && !snapshot.pages.env.show_missing {
        return None;
    }
    Some(Row::new(
        Style::new().width_len(page::FILL).between().middle(),
        (
            Text::new(source(kind, address), RUN),
            Text::new(value(entry, lang), RUN),
        ),
    ))
}

fn temperature(entry: Option<SensorEntry>, lang: Lang) -> String {
    state(
        entry,
        entry
            .and_then(|entry| entry.temperature_c_x10())
            .map(|value| format!("{} C", tenths(i32::from(value)))),
        lang,
    )
}

fn humidity(entry: Option<SensorEntry>, lang: Lang) -> String {
    state(
        entry,
        entry
            .and_then(|entry| entry.humidity_rh_x10())
            .map(|value| format!("{} %", tenths(i32::from(value)))),
        lang,
    )
}

fn pressure(entry: Option<SensorEntry>, lang: Lang) -> String {
    state(
        entry,
        entry
            .and_then(|entry| entry.pressure_pa())
            .map(|value| format!("{} hPa", tenths(value / 10))),
        lang,
    )
}

fn adc(entry: Option<SensorEntry>, lang: Lang) -> String {
    state(
        entry,
        Some(Msg::EnvPcfUnconfigured.text(lang).to_string()),
        lang,
    )
}

impl LocalPage for EnvBody {
    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if tag == Action::ShowMissing.tag() {
            self.show_missing = !self.show_missing;
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.env = EnvSnapshot {
            show_missing: self.show_missing,
        };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let show_missing = snapshot.pages.env.show_missing;
        let visible = show_missing || snapshot.sensors.environment_present();
        Body((
            Title(Msg::EnvTitle.bytes(lang)),
            Row::new(
                Style::new().width_len(page::FILL).between().middle(),
                (
                    Text::new(Msg::EnvMissing.bytes(lang), RUN),
                    Button::new(if show_missing {
                        Msg::On.bytes(lang)
                    } else {
                        Msg::Off.bytes(lang)
                    })
                    .kind(ButtonKind::Outlined)
                    .state(State::NONE.then(State::SELECTED, show_missing))
                    .tag(Action::ShowMissing.tag()),
                ),
            ),
            Scroller::new(
                snapshot.pages.scroll.first(),
                (
                    (!visible).then(|| Text::new(Msg::EnvNoHardware.bytes(lang), RUN)),
                    Section::new(Msg::EnvTemperature.bytes(lang)),
                    Each::new(TEMPERATURE_SLOTS, move |(kind, address)| {
                        slot_row(snapshot, kind, address, lang, temperature)
                    }),
                    Section::new(Msg::EnvHumidity.bytes(lang)),
                    Each::new(HUMIDITY_SLOTS, move |(kind, address)| {
                        slot_row(snapshot, kind, address, lang, humidity)
                    }),
                    Section::new(Msg::EnvPressure.bytes(lang)),
                    Each::new(PRESSURE_SLOTS, move |(kind, address)| {
                        slot_row(snapshot, kind, address, lang, pressure)
                    }),
                    Section::new(Msg::EnvAdc.bytes(lang)),
                    Each::new(ADC_SLOTS, move |(kind, address)| {
                        slot_row(snapshot, kind, address, lang, adc)
                    }),
                ),
            ),
        ))
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
            .with_repaint_ms(REPAINT_FLOOR_MS)
            .with_repaints(Repaint::When(env_moved))
    }
}

/// The page redraws when the sensor inventory, local rows or frame palette changes.
pub fn env_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.sensors != next.sensors
        || prev.pages.env != next.pages.env
        || prev.pages.scroll.first() != next.pages.scroll.first()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_slot_toggle_is_local_and_published() {
        let mut body = EnvBody::default();
        let state = DeviceState::default();
        assert!(!body.show_missing);
        assert_eq!(body.on_action(Action::ShowMissing.tag(), 0, &state), None);
        assert!(body.show_missing);
        let mut pages = PageSnapshot::default();
        body.publish(&mut pages);
        assert!(pages.env.show_missing);
    }
}
