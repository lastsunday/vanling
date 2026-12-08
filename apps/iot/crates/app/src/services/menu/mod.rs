//! The Menu page: every page the board can back, grouped by what it demonstrates, three to a row.

#[cfg(test)]
mod tests;

#[cfg(test)]
use iot_core::ui::Layout;
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Children, Each, Length, Row, Style, Text, ThemeId};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, MenuIntent, SettingsIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, Body, Scroller, Section};
use crate::shared::route::PageId;
use crate::shared::snapshot::PageContext;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::widgets::{Button, Chip};

use super::{LocalPage, Service};

const COLUMNS: usize = 3;
const GAP: i16 = 6;
const BUTTON_W: i16 = (page::CONTENT_W - GAP * (COLUMNS as i16 - 1)) / COLUMNS as i16;

const _: () = assert!(BUTTON_W == 98);

/// One named band of the grid, in [`PageId::ALL`] order so the menu and the cycle stay one list.
struct Group {
    name: Msg,
    pages: &'static [PageId],
}

const SECTIONS: [Group; 3] = [
    Group {
        name: Msg::SectionDevices,
        pages: &[
            PageId::Input,
            PageId::Attitude,
            PageId::Audio,
            PageId::Speaker,
            PageId::Camera,
            PageId::Network,
            PageId::Http,
            PageId::Env,
        ],
    },
    Group {
        name: Msg::SectionUi,
        pages: &[
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
        ],
    },
    Group {
        name: Msg::SectionGlow,
        pages: &[PageId::Lighting],
    },
];

/// The settings chips sit outside the grid, so their tags stay clear of the page codes.
/// The settings chips. A page button's tag is its wire code plus one, so zero stays "none".
const PAGE_TAG: u16 = 1;

/// The five chips in the header row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    LangEn = 100,
    LangZh,
    LangHant,
    ThemeDark,
    ThemeLight,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::LangEn,
        Self::LangZh,
        Self::LangHant,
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

impl Service for MenuBody {}

impl LocalPage for MenuBody {
    /// A tap's tag answered: the settings chips and the page grid, which is the menu's whole
    /// job. Anything else the box already took.
    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(lang) = match tag {
            t if t == Action::LangEn.tag() => Some(Lang::En),
            t if t == Action::LangZh.tag() => Some(Lang::ZhHans),
            t if t == Action::LangHant.tag() => Some(Lang::ZhHant),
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

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }
}

fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let t = move |msg: Msg| msg.bytes(lang);
    let backed = snapshot.backed;
    Body((
        Row::new(
            Style::new()
                .height(TOUCH_MIN as i16 + GAP)
                .padding(0, 0, 0, GAP)
                .middle()
                .gap(GAP),
            (
                Text::new(
                    t(Msg::MenuTitle),
                    Style::new().nowrap().font_size(Length::Px(24)).grow(1),
                ),
                Chip::new(t(Msg::LangEn))
                    .width(TOUCH_MIN as i16)
                    .height(TOUCH_MIN as i16)
                    .tag(Action::LangEn.tag())
                    .selected(lang == Lang::En),
                Chip::new(t(Msg::LangZh))
                    .width(TOUCH_MIN as i16)
                    .height(TOUCH_MIN as i16)
                    .tag(Action::LangZh.tag())
                    .selected(lang == Lang::ZhHans),
                Chip::new(t(Msg::LangHant))
                    .width(TOUCH_MIN as i16)
                    .height(TOUCH_MIN as i16)
                    .tag(Action::LangHant.tag())
                    .selected(lang == Lang::ZhHant),
                Chip::new(t(Msg::ThemeDark))
                    .width(TOUCH_MIN as i16)
                    .height(TOUCH_MIN as i16)
                    .tag(Action::ThemeDark.tag())
                    .selected(snapshot.theme == ThemeId::Dark),
                Chip::new(t(Msg::ThemeLight))
                    .width(TOUCH_MIN as i16)
                    .height(TOUCH_MIN as i16)
                    .tag(Action::ThemeLight.tag())
                    .selected(snapshot.theme == ThemeId::Light),
            ),
        ),
        Scroller::new(
            snapshot.pages.scroll.first(),
            Each::new(SECTIONS, move |section: Group| {
                (
                    Section::new(t(section.name)),
                    Each::new(section.pages.chunks(COLUMNS), move |row| {
                        Row::new(
                            Style::new().gap(GAP),
                            Each::new(row, move |&page: &PageId| {
                                let state = if page.is_backed(backed) {
                                    State::NONE
                                } else {
                                    State::DISABLED
                                };
                                Button::new(t(page_name(page)))
                                    .width(BUTTON_W)
                                    .tag(page.code() as u16 + 1)
                                    .state(state)
                            }),
                        )
                    }),
                )
            }),
        ),
    ))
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
        PageId::Http => Msg::PageHttp,
        PageId::Splash => Msg::Brand,
        PageId::Env => Msg::PageEnv,
        PageId::Text => Msg::PageText,
        PageId::Widgets => Msg::PageWidgets,
        PageId::Advanced => Msg::PageAdvanced,
        PageId::Feedback => Msg::PageFeedback,
        PageId::Extended => Msg::PageExtended,
        PageId::Chart => Msg::PageChart,
        PageId::Data => Msg::PageData,
        PageId::Planner => Msg::PagePlanner,
        PageId::Records => Msg::PageRecords,
        PageId::List => Msg::PageList,
        PageId::Scroll => Msg::PageScroll,
        PageId::Lighting => Msg::PageLighting,
        PageId::Headless => Msg::Brand,
    }
}
