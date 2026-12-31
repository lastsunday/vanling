//! Environment readings, grouped by physical slot and per PCF8591 chip. Missing-slot rows and
//! the PCF menu are local view state, so absent addresses stay compact unless asked for.

use alloc::format;
use alloc::string::{String, ToString};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, SystemIntent};
use crate::shared::model::{
    DeviceState, PCF_ADDRESSES, PCF_CHANNELS, PcfChannelKind, PcfPreset, SENSOR_ABSENT,
    SENSOR_BMP180, SENSOR_DHT12, SENSOR_FAULT, SENSOR_INVALID, SENSOR_PCF8591, SENSOR_READY,
    SensorEntry, ldr_percent, ntc_c_x10, percent,
};
use crate::shared::page::{self, Body, RUN, Scroller, Section, Title};
use crate::shared::pages::layer::REPAINT_FLOOR_MS;
use crate::shared::snapshot::{EnvMenu, EnvSnapshot, FrameSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::widgets::{Button, Divider, PopupMenu, layer, paint, popup_menu};
use crate::ui::{Children, Each, Either, NodeId, Row, Style, Text, TextAlign, Ui, Widget};

use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

const TEMPERATURE_SLOTS: [(u8, u8); 3] = [
    (SENSOR_BMP180, 0x77),
    (SENSOR_BMP180, 0x76),
    (SENSOR_DHT12, 0x5C),
];
const HUMIDITY_SLOTS: [(u8, u8); 1] = [(SENSOR_DHT12, 0x5C)];
const PRESSURE_SLOTS: [(u8, u8); 2] = [(SENSOR_BMP180, 0x77), (SENSOR_BMP180, 0x76)];

const PRESET_BASE: u16 = 0x100;
const CHANNEL_BASE: u16 = 0x200;

// Fixed PCF columns keep every chip's labels, controls and readings on the same rails.
const PCF_GAP: i16 = 4;
const PCF_AIN_W: i16 = 58;
const PCF_KIND_W: i16 = 124;
const PCF_READ_W: i16 = 116;
const PCF_PRESET_W: i16 = 112;
const PCF_HEADER_W: i16 = page::CONTENT_W - PCF_PRESET_W - PCF_GAP;
const PCF_FACE_H: i16 = 30;
const WARNING_W: i16 = 26;
const WARNING_H: i16 = 22;
const PCF_ROW: Style = Style::new().width_len(page::FILL).gap(PCF_GAP).middle();

const _: () = assert!(PCF_AIN_W + PCF_KIND_W + PCF_READ_W + 2 * PCF_GAP == page::CONTENT_W);
const _: () = assert!(PCF_HEADER_W + PCF_PRESET_W + PCF_GAP == page::CONTENT_W);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvBody {
    pub show_missing: bool,
    pub missing_open: bool,
    pub menu: Option<EnvMenu>,
}

struct WarningButton {
    tag: u16,
}

impl Widget for WarningButton {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = Theme::of(ui.screen().theme);
        let fg = ui.color(theme.warning);
        let style = theme
            .button(ui, ButtonKind::Outlined, State::NONE)
            .width(WARNING_W)
            .min_width(WARNING_W)
            .height(WARNING_H)
            .pad(0)
            .color(fg)
            .tag(self.tag);
        ui.column(style, |ui| {
            ui.text(b"!", Style::new().nowrap().color(fg));
        })
    }
}

struct AdcSection<'a> {
    title: &'a [u8],
    warning: Option<u16>,
}

impl<'a> AdcSection<'a> {
    const fn new(title: &'a [u8], warning: Option<u16>) -> Self {
        Self { title, warning }
    }
}

impl Children for AdcSection<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) {
        let theme = Theme::of(ui.screen().theme);
        ui.add(Divider::new().width(page::content_w(ui)));
        let fg = ui.color(theme.muted);
        ui.add(Row::new(
            Style::new().width_len(page::FILL).between().middle(),
            (
                Text::new(self.title, Style::new().nowrap().color(fg)),
                self.warning.map(|tag| WarningButton { tag }),
            ),
        ));
    }
}

const MISSING_POPUP_BYTES: usize = 64;
const MISSING_POPUP_W: i32 = 280;
const MISSING_POPUP_H: i32 = 60;

/// A tappable warning card listing the absent PCF addresses; any tap dismisses it.
#[derive(Clone, Copy)]
struct MissingPopup {
    open: bool,
    title: &'static [u8],
    body: [u8; MISSING_POPUP_BYTES],
    len: u8,
}

impl MissingPopup {
    fn new(open: bool, title: &'static [u8], body: &str) -> Self {
        let mut bytes = [0u8; MISSING_POPUP_BYTES];
        let len = body.len().min(MISSING_POPUP_BYTES);
        bytes[..len].copy_from_slice(&body.as_bytes()[..len]);
        Self {
            open,
            title,
            body: bytes,
            len: len as u8,
        }
    }
}

impl Widget for MissingPopup {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let style = layer(
            ui,
            self.open,
            25,
            Action::Dismiss.tag(),
            crate::shared::ui::foundation::role::TAP,
            0,
            0,
        );
        paint(ui, style, move |canvas, rect, theme| {
            if !self.open {
                return;
            }
            canvas.set_color(Some(theme.ground));
            canvas.fill_rect(rect);
            let w = MISSING_POPUP_W.min((rect.w - 16).max(0));
            let h = MISSING_POPUP_H.min(rect.h);
            let card =
                crate::ui::Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h);
            canvas.set_color(Some(theme.surface));
            canvas.fill_round_rect(card, 4);
            canvas.set_color(Some(theme.warning));
            canvas.stroke_round_rect(card, 4);
            canvas.push_clip(card);
            let title_width = canvas.measure(self.title) as i32;
            canvas.set_color(Some(theme.warning));
            canvas.draw_text(
                self.title,
                (card.x + (card.w - title_width) / 2).max(0) as usize,
                (card.y + 12).max(0) as usize,
            );
            let body = &self.body[..usize::from(self.len)];
            let body_width = canvas.measure(body) as i32;
            canvas.set_color(Some(theme.foreground));
            canvas.draw_text(
                body,
                (card.x + (card.w - body_width) / 2).max(0) as usize,
                (card.y + 34).max(0) as usize,
            );
            canvas.pop_clip();
            canvas.set_color(None);
        })
    }
}

impl Service for EnvBody {}

pub type EnvPage = ScrollPage<EnvBody, 1>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    ShowMissing = 1,
    Dismiss = 2,
    MenuCard = 3,
    MissingOpen = 4,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::ShowMissing,
        Self::Dismiss,
        Self::MenuCard,
        Self::MissingOpen,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

/// A chip control that opens either the module preset menu or one channel's kind menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trigger {
    address: u8,
    channel: Option<u8>,
}

impl Trigger {
    const fn preset(address: u8) -> Self {
        Self {
            address,
            channel: None,
        }
    }

    const fn channel(address: u8, channel: u8) -> Self {
        Self {
            address,
            channel: Some(channel),
        }
    }

    fn tag(self) -> u16 {
        let index = u16::from(self.address.wrapping_sub(0x48)) & 7;
        match self.channel {
            None => PRESET_BASE + index,
            Some(channel) => CHANNEL_BASE + index * PCF_CHANNELS as u16 + u16::from(channel),
        }
    }

    fn from_tag(tag: u16) -> Option<Self> {
        if (PRESET_BASE..PRESET_BASE + 8).contains(&tag) {
            let address = 0x48 + u8::try_from(tag - PRESET_BASE).ok()?;
            return Some(Self::preset(address));
        }
        if (CHANNEL_BASE..CHANNEL_BASE + 32).contains(&tag) {
            let offset = tag - CHANNEL_BASE;
            let address = 0x48 + u8::try_from(offset / PCF_CHANNELS as u16).ok()?;
            let channel = u8::try_from(offset % PCF_CHANNELS as u16).ok()?;
            return Some(Self::channel(address, channel));
        }
        None
    }
}

struct MenuController<'a> {
    menu: &'a mut Option<EnvMenu>,
}

impl Controller for MenuController<'_> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        let GestureIntent::Tap { tag, rect, .. } = *intent else {
            return EventResult::Ignored;
        };
        if let Some(trigger) = Trigger::from_tag(tag) {
            let anchor = i16::try_from(rect.bottom()).unwrap_or(i16::MAX);
            *self.menu = Some(EnvMenu {
                address: trigger.address,
                channel: trigger.channel,
                anchor,
            });
            return EventResult::Handled;
        }
        if self.menu.is_some() && tag == Action::Dismiss.tag() {
            *self.menu = None;
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn reset(&mut self) {
        *self.menu = None;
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

fn online_pcf(snapshot: &FrameSnapshot, address: u8) -> Option<SensorEntry> {
    snapshot
        .sensors
        .env_entry(SENSOR_PCF8591, address)
        .filter(|entry| entry.state() != SENSOR_ABSENT)
}

fn chip_status(entry: SensorEntry, lang: Lang) -> &'static str {
    match entry.state() {
        SENSOR_READY => Msg::EnvOnline.text(lang),
        SENSOR_FAULT => Msg::EnvReadFailed.text(lang),
        SENSOR_INVALID => Msg::EnvInvalid.text(lang),
        _ => Msg::EnvNoData.text(lang),
    }
}

fn chip_header(entry: SensorEntry, lang: Lang) -> String {
    format!(
        "PCF8591 · 0x{:02X} · {}",
        entry.address(),
        chip_status(entry, lang)
    )
}

fn channel_label(address: u8, channel: u8) -> String {
    format!("0x{address:02X} AIN{channel}")
}

fn kind_label(kind: PcfChannelKind, lang: Lang) -> &'static [u8] {
    match kind {
        PcfChannelKind::Unconfigured => Msg::EnvUnconfigured.bytes(lang),
        PcfChannelKind::RawAdc => Msg::EnvRawAdc.bytes(lang),
        PcfChannelKind::Ldr => Msg::EnvLdr.bytes(lang),
        PcfChannelKind::Ntc10k => Msg::EnvNtc10k.bytes(lang),
        PcfChannelKind::Potentiometer => Msg::EnvPotentiometer.bytes(lang),
    }
}

fn preset_label(preset: PcfPreset, lang: Lang) -> &'static [u8] {
    match preset {
        PcfPreset::Custom => Msg::EnvPresetCustom.bytes(lang),
        PcfPreset::Yl40 => Msg::EnvPresetYl40.bytes(lang),
        PcfPreset::AllRaw => Msg::EnvPresetAllRaw.bytes(lang),
    }
}

fn reading(entry: SensorEntry, kind: PcfChannelKind, channel: u8, lang: Lang) -> String {
    let failed = || format!("! {}", Msg::EnvReadFailed.text(lang));
    match entry.state() {
        SENSOR_READY => {}
        SENSOR_INVALID => return format!("! {}", Msg::EnvInvalid.text(lang)),
        SENSOR_FAULT => return failed(),
        _ => return format!("! {}", Msg::EnvNoData.text(lang)),
    }
    let raw = || entry.raw_adc_channel(channel);
    match kind {
        PcfChannelKind::Unconfigured => "—".to_string(),
        PcfChannelKind::RawAdc => raw().map(|value| value.to_string()).unwrap_or_else(failed),
        PcfChannelKind::Ldr => raw()
            .map(|value| format!("{}%", ldr_percent(value)))
            .unwrap_or_else(failed),
        PcfChannelKind::Potentiometer => raw()
            .map(|value| format!("{}%", percent(value)))
            .unwrap_or_else(failed),
        PcfChannelKind::Ntc10k => match raw() {
            Some(value) => ntc_c_x10(value)
                .map(|temperature| format!("{}°C", tenths(i32::from(temperature))))
                .unwrap_or_else(|| Msg::EnvOutOfRange.text(lang).to_string()),
            None => failed(),
        },
    }
}

fn missing_pcf_addresses(snapshot: &FrameSnapshot, lang: Lang) -> String {
    let mut out = String::new();
    for address in PCF_ADDRESSES {
        if online_pcf(snapshot, address).is_some() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(if lang == Lang::En { ", " } else { "、" });
        }
        out.push_str(&format!("0x{address:02X}"));
    }
    out
}

impl LocalPage for EnvBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        MenuController {
            menu: &mut self.menu,
        }
    }

    fn on_action(&mut self, tag: u16, value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if tag == Action::ShowMissing.tag() {
            self.show_missing = !self.show_missing;
            self.missing_open = false;
            return None;
        }
        if tag == Action::MissingOpen.tag() {
            self.missing_open = !self.missing_open;
            return None;
        }
        if tag == Action::Dismiss.tag() && self.missing_open {
            self.missing_open = false;
            return None;
        }
        if tag != popup_menu::ITEM {
            return None;
        }
        let menu = self.menu.take()?;
        let mut config = state.pcf_config;
        let changed = match menu.channel {
            None => {
                let preset = PcfPreset::from_code(u8::try_from(value).ok()?)?;
                config.apply_preset(menu.address, preset);
                config != state.pcf_config
            }
            Some(channel) => {
                let kind = PcfChannelKind::from_code(u8::try_from(value).ok()?)?;
                config.set_channel(menu.address, channel, kind);
                config != state.pcf_config
            }
        };
        changed.then_some(BusinessIntent::System(SystemIntent::SetPcfConfig(config)))
    }

    fn on_leave(&mut self) {
        self.menu = None;
        self.missing_open = false;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.env = EnvSnapshot {
            show_missing: self.show_missing,
            missing_open: self.missing_open,
            menu: self.menu,
        };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let show_missing = snapshot.pages.env.show_missing;
        let visible = show_missing || snapshot.sensors.environment_present();
        let preset_items: [&'static [u8]; 3] = [
            Msg::EnvPresetCustom.bytes(lang),
            Msg::EnvPresetYl40.bytes(lang),
            Msg::EnvPresetAllRaw.bytes(lang),
        ];
        let kind_items: [&'static [u8]; 5] = [
            Msg::EnvUnconfigured.bytes(lang),
            Msg::EnvRawAdc.bytes(lang),
            Msg::EnvLdr.bytes(lang),
            Msg::EnvNtc10k.bytes(lang),
            Msg::EnvPotentiometer.bytes(lang),
        ];
        let missing = missing_pcf_addresses(snapshot, lang);
        let show_warning = show_missing && !missing.is_empty();
        let menu = snapshot.pages.env.menu.filter(|menu| menu.valid());
        let open_preset = menu.filter(|menu| menu.channel.is_none());
        let open_channel = menu.filter(|menu| menu.channel.is_some());
        let preset_selected = open_preset
            .map(|menu| snapshot.pcf_config.preset(menu.address).code())
            .unwrap_or(0);
        let channel_selected = open_channel
            .and_then(|menu| {
                menu.channel.and_then(|channel| {
                    snapshot
                        .pcf_config
                        .channel(menu.address, channel)
                        .map(PcfChannelKind::code)
                })
            })
            .unwrap_or(0);
        (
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
                        AdcSection::new(
                            Msg::EnvAdc.bytes(lang),
                            show_warning.then_some(Action::MissingOpen.tag()),
                        ),
                        Each::new(PCF_ADDRESSES, move |address| {
                            let entry = online_pcf(snapshot, address)?;
                            let preset = snapshot.pcf_config.preset(address);
                            Some((
                                Row::new(
                                    PCF_ROW,
                                    (
                                        Text::new(
                                            chip_header(entry, lang),
                                            Style::new().width(PCF_HEADER_W).nowrap().ellipsis(),
                                        ),
                                        Button::new(preset_label(preset, lang))
                                            .kind(ButtonKind::Outlined)
                                            .width(PCF_PRESET_W)
                                            .visual_height(PCF_FACE_H)
                                            .tag(Trigger::preset(address).tag()),
                                    ),
                                ),
                                Each::new(0u8..PCF_CHANNELS as u8, move |channel| {
                                    let kind = snapshot
                                        .pcf_config
                                        .channel(address, channel)
                                        .unwrap_or(PcfChannelKind::Unconfigured);
                                    Row::new(
                                        PCF_ROW,
                                        (
                                            Text::new(
                                                channel_label(address, channel),
                                                Style::new().width(PCF_AIN_W).nowrap(),
                                            ),
                                            Button::new(kind_label(kind, lang))
                                                .kind(ButtonKind::Outlined)
                                                .width(PCF_KIND_W)
                                                .visual_height(PCF_FACE_H)
                                                .tag(Trigger::channel(address, channel).tag()),
                                            Text::new(
                                                reading(entry, kind, channel, lang),
                                                Style::new()
                                                    .width(PCF_READ_W)
                                                    .nowrap()
                                                    .text_align(TextAlign::End),
                                            ),
                                        ),
                                    )
                                }),
                            ))
                        }),
                    ),
                ),
            )),
            Either::new(
                open_channel.is_none(),
                PopupMenu::new(preset_items, preset_selected)
                    .open(open_preset.is_some())
                    .anchor(open_preset.map_or(0, |menu| menu.anchor))
                    .tag(Action::MenuCard.tag())
                    .dismiss(Action::Dismiss.tag()),
                PopupMenu::new(kind_items, channel_selected)
                    .open(open_channel.is_some())
                    .anchor(open_channel.map_or(0, |menu| menu.anchor))
                    .tag(Action::MenuCard.tag())
                    .dismiss(Action::Dismiss.tag()),
            ),
            MissingPopup::new(
                show_warning && snapshot.pages.env.missing_open,
                Msg::EnvMissingPcf.bytes(lang),
                &missing,
            ),
        )
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
            .with_repaint_ms(REPAINT_FLOOR_MS)
            .with_repaints(Repaint::When(env_moved))
    }
}

/// The page redraws when the sensor inventory, PCF configuration, local rows or frame palette
/// changes.
pub fn env_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.sensors != next.sensors
        || prev.pcf_config != next.pcf_config
        || prev.pages.env != next.pages.env
        || prev.pages.scroll.first() != next.pages.scroll.first()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::{PcfConfig, SensorSnapshot};
    use crate::shared::ui::interaction::controller::Controller;
    use crate::ui::Rect;

    fn tap(tag: u16, bottom: i32) -> GestureIntent {
        GestureIntent::Tap {
            id: 0,
            tag,
            value: 0,
            rect: Rect::new(0, bottom - 30, 100, 30),
        }
    }

    #[test]
    fn missing_slot_toggle_and_warning_popup_are_local_and_published() {
        let mut body = EnvBody::default();
        let state = DeviceState::default();
        assert!(!body.show_missing);
        assert_eq!(body.on_action(Action::ShowMissing.tag(), 0, &state), None);
        assert!(body.show_missing);
        assert_eq!(body.on_action(Action::MissingOpen.tag(), 0, &state), None);
        assert!(body.missing_open);
        let mut pages = PageSnapshot::default();
        body.publish(&mut pages);
        assert!(pages.env.show_missing);
        assert!(pages.env.missing_open);
        assert_eq!(body.on_action(Action::Dismiss.tag(), 0, &state), None);
        assert!(!body.missing_open);
        assert_eq!(body.on_action(Action::MissingOpen.tag(), 0, &state), None);
        assert_eq!(body.on_action(Action::ShowMissing.tag(), 0, &state), None);
        assert!(!body.show_missing);
        assert!(
            !body.missing_open,
            "hiding missing slots closes the warning popup"
        );
        body.on_action(Action::MissingOpen.tag(), 0, &state);
        body.on_leave();
        assert!(!body.missing_open);
    }

    #[test]
    fn trigger_tags_round_trip_and_stay_unique() {
        let mut tags = alloc::vec::Vec::new();
        for index in 0..8u8 {
            let address = 0x48 + index;
            let preset = Trigger::preset(address);
            assert_eq!(Trigger::from_tag(preset.tag()), Some(preset));
            tags.push(preset.tag());
            for channel in 0..4u8 {
                let trigger = Trigger::channel(address, channel);
                assert_eq!(Trigger::from_tag(trigger.tag()), Some(trigger));
                tags.push(trigger.tag());
            }
        }
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), 40);
        assert_eq!(Trigger::from_tag(Action::ShowMissing.tag()), None);
        assert_eq!(Trigger::from_tag(Action::Dismiss.tag()), None);
        assert_eq!(Trigger::from_tag(popup_menu::ITEM), None);
    }

    #[test]
    fn opening_a_menu_records_target_and_anchor_and_dismiss_closes_it() {
        let mut body = EnvBody::default();
        let trigger = Trigger::channel(0x4A, 2).tag();
        let open = tap(trigger, 70);
        assert!(
            body.controllers().handle_event(&open).is_handled(),
            "the chip control claims its own tap"
        );
        assert_eq!(
            body.menu,
            Some(EnvMenu::channel(0x4A, 2, 70)),
            "the menu hangs from the control's bottom edge"
        );
        let mut pages = PageSnapshot::default();
        body.publish(&mut pages);
        assert_eq!(pages.env.menu, body.menu);
        let dismiss = tap(Action::Dismiss.tag(), 0);
        assert!(body.controllers().handle_event(&dismiss).is_handled());
        assert_eq!(body.menu, None);
    }

    #[test]
    fn preset_and_channel_choices_return_updated_configuration() {
        let mut body = EnvBody::default();
        let state = DeviceState::default();
        let open = tap(Trigger::preset(0x48).tag(), 40);
        assert!(body.controllers().handle_event(&open).is_handled());
        let intent = body
            .on_action(popup_menu::ITEM, PcfPreset::Yl40.code().into(), &state)
            .expect("a preset emits a config intent");
        let BusinessIntent::System(SystemIntent::SetPcfConfig(config)) = intent else {
            panic!("expected a PCF config intent");
        };
        assert_eq!(
            config.channels(0x48),
            Some([
                PcfChannelKind::Ldr,
                PcfChannelKind::Ntc10k,
                PcfChannelKind::Unconfigured,
                PcfChannelKind::Potentiometer,
            ])
        );
        assert_eq!(config.preset(0x48), PcfPreset::Yl40);
        assert_eq!(body.menu, None);

        let mut configured = state;
        configured.pcf_config = config;
        let open = tap(Trigger::channel(0x48, 2).tag(), 60);
        assert!(body.controllers().handle_event(&open).is_handled());
        let intent = body
            .on_action(
                popup_menu::ITEM,
                PcfChannelKind::Ldr.code().into(),
                &configured,
            )
            .expect("a channel edit emits a config intent");
        let BusinessIntent::System(SystemIntent::SetPcfConfig(edited)) = intent else {
            panic!("expected a PCF config intent");
        };
        assert_eq!(edited.preset(0x48), PcfPreset::Custom);
        assert_eq!(edited.channel(0x48, 2), Some(PcfChannelKind::Ldr));
        assert_eq!(
            edited.channel(0x48, 0),
            Some(PcfChannelKind::Ldr),
            "a single edit leaves the other channels alone"
        );
    }

    #[test]
    fn choosing_custom_changes_nothing_and_emits_no_intent() {
        let mut body = EnvBody::default();
        let mut state = DeviceState::default();
        let mut config = PcfConfig::default();
        config.apply_preset(0x48, PcfPreset::Yl40);
        state.pcf_config = config;
        let open = tap(Trigger::preset(0x48).tag(), 40);
        assert!(body.controllers().handle_event(&open).is_handled());
        assert_eq!(
            body.on_action(popup_menu::ITEM, PcfPreset::Custom.code().into(), &state),
            None
        );
        assert_eq!(body.menu, None);
    }

    #[test]
    fn readings_hide_unconfigured_values_and_report_failures() {
        let ready = SensorEntry::pcf8591(0x48, SENSOR_READY, [127, 10, 128, 255]);
        assert_eq!(
            reading(ready, PcfChannelKind::Unconfigured, 0, Lang::ZhHans),
            "—"
        );
        assert_eq!(
            reading(ready, PcfChannelKind::RawAdc, 1, Lang::ZhHans),
            "10"
        );
        assert_eq!(reading(ready, PcfChannelKind::Ldr, 0, Lang::ZhHans), "50%");
        assert_eq!(
            reading(ready, PcfChannelKind::Ldr, 3, Lang::ZhHans),
            "0%",
            "the YL-40 LDR reads lower in brighter light, so full raw is dark"
        );
        assert_eq!(
            reading(ready, PcfChannelKind::Potentiometer, 0, Lang::ZhHans),
            "50%"
        );
        assert_eq!(
            reading(ready, PcfChannelKind::Ntc10k, 3, Lang::ZhHans),
            "超出范围",
            "endpoint is out of range, not a normal temperature"
        );
        let fault = SensorEntry::pcf8591(0x48, SENSOR_FAULT, [127, 10, 128, 255]);
        assert_eq!(
            reading(fault, PcfChannelKind::RawAdc, 0, Lang::ZhHans),
            "! 读取失败",
            "a fault never shows the last value"
        );
        assert_eq!(
            chip_header(fault, Lang::ZhHans),
            "PCF8591 · 0x48 · 读取失败"
        );
        assert_eq!(chip_header(ready, Lang::ZhHans), "PCF8591 · 0x48 · 在线");
    }

    #[test]
    fn pcf_controls_keep_fixed_aligned_columns_and_touch_targets() {
        use crate::shared::pages::layer::LocalPage;
        use crate::shared::surface::{finish, headless};
        use crate::ui::panel::TOUCH_MIN;

        let mut snapshot = FrameSnapshot::default();
        snapshot.lang = Lang::En;
        let mut sensors = SensorSnapshot::default();
        let entries: alloc::vec::Vec<_> = (0..8u8)
            .map(|index| SensorEntry::pcf8591(0x48 + index, SENSOR_READY, [100, 120, 140, 160]))
            .collect();
        sensors.set(&entries);
        snapshot.sensors = sensors;

        let mut ui = headless();
        <EnvBody as LocalPage>::view(&snapshot, &mut ui);
        finish(&mut ui);

        let mut preset_x = None;
        let mut kind_x = None;
        for address in PCF_ADDRESSES {
            let (_, preset) = ui
                .tags()
                .find(|(tag, _)| *tag == Trigger::preset(address).tag())
                .expect("the preset control is laid out");
            assert_eq!(preset.w, i32::from(PCF_PRESET_W));
            assert_eq!(
                preset.h, TOUCH_MIN as i32,
                "the face stays compact inside a touch target"
            );
            match preset_x {
                None => preset_x = Some(preset.x),
                Some(x) => assert_eq!(preset.x, x, "preset controls share one column"),
            }
            for channel in 0..PCF_CHANNELS as u8 {
                let (_, kind) = ui
                    .tags()
                    .find(|(tag, _)| *tag == Trigger::channel(address, channel).tag())
                    .expect("the channel control is laid out");
                assert_eq!(kind.w, i32::from(PCF_KIND_W));
                assert_eq!(kind.h, TOUCH_MIN as i32);
                match kind_x {
                    None => kind_x = Some(kind.x),
                    Some(x) => assert_eq!(kind.x, x, "channel controls share one column"),
                }
            }
        }
    }

    #[test]
    fn missing_addresses_are_a_compact_list_for_the_warning_popup() {
        let mut snapshot = FrameSnapshot::default();
        let mut sensors = SensorSnapshot::default();
        sensors.set(&[SensorEntry::pcf8591(0x48, SENSOR_READY, [0; 4])]);
        snapshot.sensors = sensors;
        assert_eq!(
            missing_pcf_addresses(&snapshot, Lang::ZhHans),
            "0x49、0x4A、0x4B、0x4C、0x4D、0x4E、0x4F"
        );
    }

    #[test]
    fn missing_warning_button_is_absented_when_the_toggle_is_off() {
        use crate::shared::pages::layer::LocalPage;
        use crate::shared::surface::{finish, headless};

        let mut snapshot = FrameSnapshot::default();
        snapshot.lang = Lang::En;
        let mut sensors = SensorSnapshot::default();
        sensors.set(&[SensorEntry::pcf8591(0x48, SENSOR_READY, [0; 4])]);
        snapshot.sensors = sensors;

        let mut closed = headless();
        <EnvBody as LocalPage>::view(&snapshot, &mut closed);
        finish(&mut closed);
        assert!(
            !closed
                .tags()
                .any(|(tag, _)| tag == Action::MissingOpen.tag()),
            "the warning button follows the missing-slot toggle"
        );

        snapshot.pages.env.show_missing = true;
        let mut open = headless();
        <EnvBody as LocalPage>::view(&snapshot, &mut open);
        finish(&mut open);
        let (_, button) = open
            .tags()
            .find(|(tag, _)| *tag == Action::MissingOpen.tag())
            .expect("the warning button is laid out");
        assert_eq!(button.w, i32::from(WARNING_W));
        assert_eq!(button.h, i32::from(WARNING_H));
        let (_, preset) = open
            .tags()
            .find(|(tag, _)| *tag == Trigger::preset(0x48).tag())
            .expect("the chip preset is laid out");
        assert!(
            button.bottom() <= preset.y,
            "the warning button sits in the ADC heading above the chips"
        );
    }
}
