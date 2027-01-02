//! The Menu page: every page the board can back, grouped by what it demonstrates, three to a row.

pub use crate::ui::panel::TOUCH_MIN;
pub use crate::ui::{Children, Each, Length, Row, Style, Text, ThemeId, Widget, Wrap};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::{BusinessIntent, MenuIntent, SettingsIntent};
pub use crate::shared::model::DeviceState;
pub use crate::shared::page::{self, Body, Scroller, Section};
pub use crate::shared::route::PageId;
pub use crate::shared::snapshot::PageContext;
pub use crate::shared::ui::foundation::state::State;
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::widgets::{Button, Chip};

pub use crate::shared::pages::layer::{LocalPage, ScrollPage, Service};

pub const COLUMNS: usize = 3;
pub const GAP: i16 = 6;
pub const fn button_width(width: i16) -> i16 {
    (width - GAP * (COLUMNS as i16 - 1)) / COLUMNS as i16
}

pub const BUTTON_W: i16 = button_width(page::CONTENT_W);

/// One named band of the grid, in [`PageId::ALL`] order so the menu and the cycle stay one list.
pub struct Group {
    pub name: Msg,
    pub pages: &'static [PageId],
}

pub const SECTIONS: [Group; 3] = [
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
            PageId::Server,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Files,
            PageId::Video,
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
        pages: &[PageId::Lighting, PageId::Rgb],
    },
];

/// A page button's tag is its wire code plus one, so zero stays "none"; the settings chips
/// start at 100, clear of every page code.
pub const PAGE_TAG: u16 = 1;

/// Header chips, numbered clear of the page codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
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

pub type MenuPage = ScrollPage<MenuBody, 1>;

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
        page.is_available(state.backed, state.surface_roles)
            .then_some(BusinessIntent::Menu(MenuIntent::Choose {
                page: page.code(),
            }))
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }
}

pub struct MenuHeader {
    pub lang: Lang,
    pub theme: ThemeId,
}

impl Widget for MenuHeader {
    fn build(self, ui: &mut crate::ui::Ui<'_, '_>) -> crate::ui::NodeId {
        let lang = self.lang;
        let theme = self.theme;
        let t = move |msg: Msg| msg.bytes(lang);
        let chip = |label: Msg, action: Action, selected: bool| {
            Chip::new(label.bytes(lang))
                .width(TOUCH_MIN as i16)
                .height(TOUCH_MIN as i16)
                .tag(action.tag())
                .selected(selected)
        };
        let title = Text::new(
            t(Msg::MenuTitle),
            Style::new().nowrap().font_size(Length::Px(24)).grow(1),
        );
        let chips = (
            chip(Msg::LangEn, Action::LangEn, lang == Lang::En),
            chip(Msg::LangZh, Action::LangZh, lang == Lang::ZhHans),
            chip(Msg::LangHant, Action::LangHant, lang == Lang::ZhHant),
            chip(Msg::ThemeDark, Action::ThemeDark, theme == ThemeId::Dark),
            chip(Msg::ThemeLight, Action::ThemeLight, theme == ThemeId::Light),
        );
        if ui.viewport().width >= crate::ui::panel::PANEL_COLUMNS {
            let row = Row::new(
                Style::new()
                    .height(TOUCH_MIN as i16 + GAP)
                    .padding(0, 0, 0, GAP)
                    .middle()
                    .gap(GAP),
                (title, chips),
            );
            Widget::build(row, ui)
        } else {
            ui.column(Style::new().gap(2), |ui| {
                Widget::build(
                    Text::new(
                        t(Msg::MenuTitle),
                        Style::new().nowrap().font_size(Length::Px(24)),
                    ),
                    ui,
                );
                Widget::build(Wrap::new(Style::new().middle().gap(GAP), chips), ui);
            })
        }
    }
}

pub fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let t = move |msg: Msg| msg.bytes(lang);
    let backed = snapshot.backed;
    let roles = snapshot.surface_roles;
    Body((
        MenuHeader {
            lang,
            theme: snapshot.theme,
        },
        Scroller::new(
            snapshot.pages.scroll.first(),
            Each::new(SECTIONS, move |section: Group| {
                (
                    Section::new(t(section.name)),
                    Each::new(section.pages.chunks(COLUMNS), move |row| {
                        Row::new(
                            Style::new().gap(GAP),
                            Each::new(row, move |&page: &PageId| {
                                let state = if page.is_available(backed, roles) {
                                    State::NONE
                                } else {
                                    State::DISABLED
                                };
                                page::sized(
                                    Button::new(t(page_name(page)))
                                        .tag(page.code() as u16 + 1)
                                        .state(state),
                                    button_width,
                                )
                            }),
                        )
                    }),
                )
            }),
        ),
    ))
}

pub fn page_name(page: PageId) -> Msg {
    match page {
        PageId::Menu => Msg::PageMenu,
        PageId::Input => Msg::PageInput,
        PageId::Attitude => Msg::PageAttitude,
        PageId::Audio => Msg::PageAudio,
        PageId::Speaker => Msg::PageSpeaker,
        PageId::Camera => Msg::PageCamera,
        PageId::Network => Msg::PageNetwork,
        PageId::Http => Msg::PageHttp,
        PageId::Server => Msg::PageServer,
        PageId::Splash => Msg::Brand,
        PageId::Env => Msg::PageEnv,
        PageId::Clock => Msg::PageClock,
        PageId::System => Msg::PageSystem,
        PageId::Text => Msg::PageText,
        PageId::Video => Msg::PageVideo,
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
        PageId::Rgb => Msg::PageRgb,
        PageId::Files => Msg::PageFiles,
        PageId::Headless => Msg::Brand,
    }
}
