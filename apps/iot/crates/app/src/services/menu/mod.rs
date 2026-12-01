//! The Menu page: every page the board can back, grouped by what it demonstrates, three to a row.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
#[cfg(test)]
use iot_core::ui::Layout;
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Length, Style, ThemeId, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::GestureIntent;
use crate::shared::intent::{BusinessIntent, InputIntent, MenuIntent, SettingsIntent};
use crate::shared::model::DeviceState;
use crate::shared::page;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::state::State;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{Button, Chip};

use super::PageBody;
use super::gesture;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuBody;

pub type MenuPage = crate::services::ScrollPage<MenuBody, 1>;

impl MenuBody {
    /// The point at the centre of a listed page's button.
    #[cfg(test)]
    pub(crate) fn button_centre(&self, layout: &Layout, page: PageId) -> Option<(u16, u16)> {
        let rect = layout.rect(page.code() as u16 + 1)?;
        Some((
            u16::try_from(rect.x + rect.w / 2).ok()?,
            u16::try_from(rect.y + rect.h / 2).ok()?,
        ))
    }
}

impl GestureSource for MenuBody {
    /// Every control the menu draws carries its tag; the box takes everything else.
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { .. }) = op.event else {
            return None;
        };
        Some(GestureIntent::Tap {
            tag: target.tag()?,
            value: 0,
        })
    }
}

impl PageBody for MenuBody {
    fn claim(&self, input: &InputIntent, target: &Target) -> Option<GestureIntent> {
        gesture::sample(self, input, target)
    }

    /// A tap's tag answered: the settings chips and the page grid, which is the menu's whole
    /// job. Anything else the box already took.
    fn handle(&mut self, intent: GestureIntent, state: &DeviceState) -> Option<BusinessIntent> {
        let GestureIntent::Tap { tag, .. } = intent else {
            return None;
        };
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

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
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
        page::scroller(ui, snapshot.pages.scroll.first(), |ui| {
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
