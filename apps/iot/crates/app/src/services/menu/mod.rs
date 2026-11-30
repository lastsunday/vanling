//! The Menu page: every page the board can back, grouped by what it demonstrates, three to a row.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Layout, Length, Style, ThemeId, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, InputIntent, MenuIntent, SettingsIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page;
use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, MenuSnapshot, PageSnapshot};
use crate::shared::ui::scroll::{DRAG_SLOP, Drag, Press, lift, swipe_lines};
use crate::shared::ui::state::State;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{Button, Chip};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

const COLUMNS: usize = 3;
const BUTTON_W: i16 = 98;
const GAP: i16 = 6;

/// One named band of the grid, in [`PageId::ALL`] order so the menu and the cycle stay one list.
struct Section {
    name: Msg,
    pages: &'static [PageId],
}

const SECTIONS: [Section; 3] = [
    Section {
        name: Msg::SectionDevices,
        pages: &[
            PageId::Input,
            PageId::Attitude,
            PageId::Audio,
            PageId::Speaker,
            PageId::Camera,
            PageId::Network,
            PageId::Env,
        ],
    },
    Section {
        name: Msg::SectionUi,
        pages: &[
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
        ],
    },
    Section {
        name: Msg::SectionGlow,
        pages: &[PageId::Lighting],
    },
];

/// The settings chips sit outside the grid, so their tags stay clear of the page codes.
/// The settings chips. A page button's tag is its wire code plus one, so zero stays "none".
const PAGE_TAG: u16 = 1;

/// The four chips in the header row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    LangEn = 100,
    LangZh,
    ThemeDark,
    ThemeLight,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::LangEn,
        Self::LangZh,
        Self::ThemeDark,
        Self::ThemeLight,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuPage {
    scroll: Scroller,
    drag: Option<Drag>,
    press: Option<Press>,
}

impl Default for MenuPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            drag: None,
            press: None,
        }
    }
}

impl MenuPage {
    fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
        if self.drag.is_some() {
            return false;
        }
        self.scroll.drag(area, 0);
        self.drag = Some(Drag::new(id, area, y, at_ms));
        true
    }

    /// The point at the centre of a listed page's button.
    #[cfg(test)]
    pub(crate) fn button_centre(&self, layout: &Layout, page: PageId) -> Option<(u16, u16)> {
        let rect = layout.rect(page.code() as u16 + 1)?;
        Some((
            u16::try_from(rect.x + rect.w / 2).ok()?,
            u16::try_from(rect.y + rect.h / 2).ok()?,
        ))
    }

    fn snapshot(&self) -> MenuSnapshot {
        MenuSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
        }
    }
}

impl super::Service for MenuPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Menu(intent) = intent else {
            return (None, Effects::default());
        };
        match *intent {
            // The manager turns a choice into navigation; the page owns no destination.
            MenuIntent::Choose { .. } => {}
            MenuIntent::Press { id, tag, x, y } => {
                // A press over a button is only remembered: a tap that never moves still has
                // to reach that button, while the first drag claims the region beneath it.
                let x = i16::try_from(x).unwrap_or(i16::MAX);
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                self.press = Some(Press { id, tag, x, y });
                if tag == 0
                    && let Some(area) = self.scroll.area_at(i32::from(x), i32::from(y))
                {
                    self.claim(id, area, y, 0);
                    self.press = None;
                }
            }
            MenuIntent::Drag { id, x, y, at_ms } => {
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                if let Some(drag) = self.drag.as_mut().filter(|drag| drag.id == id) {
                    let delta = drag.step(y, at_ms);
                    self.scroll.drag(drag.area, delta);
                } else if let Some(press) = self.press.take().filter(|press| press.id == id) {
                    if let Some(area) = self.scroll.area_at(i32::from(press.x), i32::from(press.y))
                    {
                        self.scroll.drag(area, 0);
                        let mut drag = Drag::new(id, area, press.y, 0);
                        let delta = drag.step(y, at_ms);
                        self.scroll.drag(area, delta);
                        self.drag = Some(drag);
                    }
                } else if let Some(area) = self.scroll.area_at(i32::from(x), i32::from(y)) {
                    self.claim(id, area, y, at_ms);
                }
            }
            MenuIntent::Release {
                id,
                area,
                lines,
                speed,
                at_ms,
            } => {
                self.press = None;
                if let Some((area, speed)) = lift(&mut self.drag, id, at_ms) {
                    self.scroll.fling(area, speed);
                }
                self.scroll
                    .scroll(area, lines, if lines == 0 { 0 } else { speed });
            }
            MenuIntent::Scroll { area, lines, speed } => {
                self.scroll.scroll(area, lines, speed);
            }
        }
        (None, Effects::default())
    }
}

impl super::LocalPage for MenuPage {
    fn scrolling(&self) -> bool {
        self.scroll.moving()
    }

    fn stop_scrolling(&mut self, id: u8) {
        self.scroll.stop(id);
    }
    fn bind(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let tracked = self.drag.as_ref().map(|drag| drag.area);
        let area = |x: u16, y: u16| self.scroll.area_at(i32::from(x), i32::from(y));
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => {
                if let Some(area) = tracked {
                    return Some(BusinessIntent::Menu(MenuIntent::Release {
                        id,
                        area,
                        lines: 0,
                        speed: 0,
                        at_ms: Some(at_ms),
                    }));
                }
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                if let Some(lang) = match tag {
                    t if t == Action::LangEn.tag() => Some(Lang::En),
                    t if t == Action::LangZh.tag() => Some(Lang::ZhHans),
                    _ => None,
                } {
                    return Some(BusinessIntent::Settings(SettingsIntent::SetLang { lang }));
                }
                if let Some(theme) = match tag {
                    t if t == Action::ThemeDark.tag() => Some(ThemeId::Dark),
                    t if t == Action::ThemeLight.tag() => Some(ThemeId::Light),
                    _ => None,
                } {
                    return Some(BusinessIntent::Settings(SettingsIntent::SetTheme { theme }));
                }
                let page = PageId::from_code(u8::try_from(tag.checked_sub(PAGE_TAG)?).ok()?)?;
                page.is_backed(state.backed)
                    .then_some(BusinessIntent::Menu(MenuIntent::Choose {
                        page: page.code(),
                    }))
            }
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
                if tag == 0 && area(x, y).is_none() {
                    return None;
                }
                Some(BusinessIntent::Menu(MenuIntent::Press { id, tag, x, y }))
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                if let Some(press) = self.press.filter(|press| press.id == id) {
                    let dx = i32::from(x) - i32::from(press.x);
                    let dy = i32::from(y) - i32::from(press.y);
                    if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                        return None;
                    }
                }
                Some(BusinessIntent::Menu(MenuIntent::Drag { id, x, y, at_ms }))
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                x,
                y,
                held_ms,
                distance_px,
                at_ms,
                ..
            }) => {
                let (lines, speed) = swipe_lines(direction, distance_px, held_ms);
                let area = tracked.or_else(|| area(x, y))?;
                Some(BusinessIntent::Menu(MenuIntent::Release {
                    id,
                    area,
                    lines,
                    speed,
                    at_ms: Some(at_ms),
                }))
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => {
                let area = tracked.or_else(|| area(x, y))?;
                Some(BusinessIntent::Menu(MenuIntent::Release {
                    id,
                    area,
                    lines: 0,
                    speed: 0,
                    at_ms: None,
                }))
            }
            _ => None,
        }
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.menu = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.drag = None;
        self.press = None;
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let backed = snapshot.backed;
    page::body(ui, |ui| {
        ui.row(
            Style::new()
                .height(TOUCH_MIN as i16 + GAP)
                .padding(0, 0, 0, GAP)
                .middle()
                .gap(GAP),
            |ui| {
                ui.text(
                    Msg::MenuTitle.bytes(lang),
                    Style::new().nowrap().font_size(Length::Px(24)).grow(1),
                );
                ui.add(
                    Chip::new(Msg::LangEn.bytes(lang))
                        .width(TOUCH_MIN as i16)
                        .height(TOUCH_MIN as i16)
                        .tag(Action::LangEn.tag())
                        .selected(lang == Lang::En),
                );
                ui.add(
                    Chip::new(Msg::LangZh.bytes(lang))
                        .width(TOUCH_MIN as i16)
                        .height(TOUCH_MIN as i16)
                        .tag(Action::LangZh.tag())
                        .selected(lang == Lang::ZhHans),
                );
                ui.add(
                    Chip::new(Msg::ThemeDark.bytes(lang))
                        .width(TOUCH_MIN as i16)
                        .height(TOUCH_MIN as i16)
                        .tag(Action::ThemeDark.tag())
                        .selected(snapshot.theme == ThemeId::Dark),
                );
                ui.add(
                    Chip::new(Msg::ThemeLight.bytes(lang))
                        .width(TOUCH_MIN as i16)
                        .height(TOUCH_MIN as i16)
                        .tag(Action::ThemeLight.tag())
                        .selected(snapshot.theme == ThemeId::Light),
                );
            },
        );
        page::scroller(ui, snapshot.pages.menu.area, |ui| {
            let theme = *Theme::of(snapshot.theme);
            for section in &SECTIONS {
                page::section(ui, section.name.bytes(lang), &theme);
                for row in section.pages.chunks(COLUMNS) {
                    ui.row(Style::new().gap(GAP), |ui| {
                        for &page in row {
                            let state = if page.is_backed(backed) {
                                State::NONE
                            } else {
                                State::DISABLED
                            };
                            ui.add(
                                Button::new(page_name(page).bytes(lang))
                                    .width(BUTTON_W)
                                    .tag(page.code() as u16 + 1)
                                    .state(state),
                            );
                        }
                    });
                }
            }
        });
    });
}

/// The page's own name, in the menu's words.
fn page_name(page: PageId) -> Msg {
    match page {
        PageId::Menu => Msg::PageMenu,
        PageId::Input => Msg::PageInput,
        PageId::Attitude => Msg::PageAttitude,
        PageId::Audio => Msg::PageAudio,
        PageId::Speaker => Msg::PageSpeaker,
        PageId::Camera => Msg::PageCamera,
        PageId::Network => Msg::PageNetwork,
        PageId::Splash => Msg::Brand,
        PageId::Env => Msg::PageEnv,
        PageId::Text => Msg::PageText,
        PageId::Widgets => Msg::PageWidgets,
        PageId::Advanced => Msg::PageAdvanced,
        PageId::Feedback => Msg::PageFeedback,
        PageId::Extended => Msg::PageExtended,
        PageId::Data => Msg::PageData,
        PageId::Planner => Msg::PagePlanner,
        PageId::Records => Msg::PageRecords,
        PageId::List => Msg::PageList,
        PageId::Lighting => Msg::PageLighting,
        PageId::Headless => Msg::Brand,
    }
}
