use super::*;
use crate::services::LocalPage;
use crate::services::layout_of;
use crate::shared::i18n::Lang;
use crate::shared::intent::InputIntent;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::{Panel, finish, headless};
use iot_core::drivers::board::Backed;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::drivers::motion::MotionCapabilities;
use iot_core::ui::font::Metrics;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Canvas, Layout, MAX_NODES, PX, PaintScreen};

const COUNT: usize = {
    let mut count = 0;
    let mut index = 0;
    while index < SECTIONS.len() {
        count += SECTIONS[index].pages.len();
        index += 1;
    }
    count
};

/// Every page the menu offers, in the grid's own order.
fn entries() -> impl Iterator<Item = PageId> {
    SECTIONS
        .iter()
        .flat_map(|section| section.pages.iter().copied())
}

fn layout(page: &MenuPage) -> Layout {
    layout_of(page, PageId::Menu)
}

const ALL: Backed = Backed {
    motion: Some(MotionCapabilities::EMPTY),
    audio: true,
    playback: true,
    camera: true,
    network: true,
    recording: true,
};

fn op(event: GestureEvent) -> InputIntent {
    InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    }
}

fn tap(x: u16, y: u16) -> InputIntent {
    op(GestureEvent::Tap {
        id: 0,
        x,
        y,
        held_ms: 0,
        at_ms: 0,
    })
}

fn page_at(page: &MenuPage, x: i32, y: i32) -> Option<PageId> {
    let tag = layout(page).at(x, y)?;
    PageId::from_code(u8::try_from(tag.checked_sub(1)?).ok()?)
}

/// Brings `content_y` into the middle of the box, so a row below the fold can be touched.
fn scroll_to(page: &mut MenuPage, content_y: i32) {
    let area = page.scroll.areas()[0];
    let max = i32::from(area.max());
    let target = (content_y - (area.rect.y + area.rect.h / 2)).clamp(0, max);
    let delta = i16::try_from(target - i32::from(area.offset)).unwrap_or(0);
    page.scroll.drag(0, delta);
}

#[test]
fn the_menu_lists_every_page_but_itself_and_the_splash() {
    let listed = entries().collect::<alloc::vec::Vec<_>>();
    assert_eq!(listed.len(), COUNT);
    assert!(!listed.contains(&PageId::Menu));
    assert!(!listed.contains(&PageId::Splash));
    assert!(listed.contains(&PageId::Camera));
}

#[test]
fn every_listed_page_sits_in_exactly_one_section() {
    let mut listed = entries().collect::<alloc::vec::Vec<_>>();
    listed.sort_by_key(|page| page.code());
    let mut expected = PageId::ALL
        .into_iter()
        .filter(|page| !page.is_transient() && *page != PageId::Menu)
        .collect::<alloc::vec::Vec<_>>();
    expected.sort_by_key(|page| page.code());
    assert_eq!(listed, expected);
    assert!(SECTIONS.iter().all(|section| !section.pages.is_empty()));
}

#[test]
fn the_grid_and_the_button_walk_one_order() {
    let listed = entries().collect::<alloc::vec::Vec<_>>();
    let walked = PageId::ALL
        .into_iter()
        .filter(|page| !page.is_transient() && *page != PageId::Menu)
        .collect::<alloc::vec::Vec<_>>();
    assert_eq!(
        listed, walked,
        "a tap on the button must visit pages in the order the menu shows them"
    );
}

#[test]
fn every_section_name_fits_the_grid() {
    let metrics = Metrics::at(12);
    for section in &SECTIONS {
        for lang in Lang::ALL {
            let width = metrics.measure(section.name.bytes(*lang));
            assert!(
                width <= usize::try_from(page::CONTENT_W).unwrap(),
                "{:?} in {lang:?} is {width} px wide",
                section.name
            );
        }
    }
}

#[test]
fn a_language_chip_asks_for_its_language() {
    let mut page = MenuPage::default();
    let layout = layout(&page);
    for (tag, lang) in [
        (Action::LangEn.tag(), Lang::En),
        (Action::LangZh.tag(), Lang::ZhHans),
        (Action::LangHant.tag(), Lang::ZhHant),
    ] {
        let rect = layout.rect(tag).expect("the chip is laid out");
        assert_eq!(
            page.on_input(
                &tap((rect.x + 2) as u16, (rect.y + 2) as u16),
                &DeviceState::default(),
                &layout,
            ),
            Some(BusinessIntent::Settings(SettingsIntent::SetLang { lang }))
        );
    }
}

#[test]
fn a_theme_chip_asks_for_its_theme() {
    let mut page = MenuPage::default();
    let layout = layout(&page);
    for (tag, theme) in [
        (Action::ThemeDark.tag(), ThemeId::Dark),
        (Action::ThemeLight.tag(), ThemeId::Light),
    ] {
        let rect = layout.rect(tag).expect("the chip is laid out");
        assert_eq!(
            page.on_input(
                &tap((rect.x + 2) as u16, (rect.y + 2) as u16),
                &DeviceState::default(),
                &layout,
            ),
            Some(BusinessIntent::Settings(SettingsIntent::SetTheme { theme }))
        );
    }
}

#[test]
fn the_settings_chips_are_touch_sized() {
    let page = MenuPage::default();
    let layout = layout(&page);
    for tag in Action::ALL.iter().map(|action| action.tag()) {
        let rect = layout.rect(tag).expect("the chip is laid out");
        assert!(
            rect.w >= TOUCH_MIN as i32 && rect.h >= TOUCH_MIN as i32,
            "chip {tag} is {}x{}",
            rect.w,
            rect.h
        );
    }
}

#[test]
fn a_button_centre_maps_to_the_page_drawn_there() {
    let mut page = MenuPage::default();
    for expected in entries() {
        let offset = i32::from(page.scroll.areas()[0].offset);
        let rect = layout(&page)
            .rect(expected.code() as u16 + 1)
            .expect("the page is listed");
        scroll_to(&mut page, rect.y + rect.h / 2 + offset);
        let (x, y) = page
            .button_centre(&layout(&page), expected)
            .expect("the page is listed");
        assert_eq!(page_at(&page, i32::from(x), i32::from(y)), Some(expected));
    }
}

#[test]
fn the_gaps_between_buttons_are_not_buttons() {
    let mut page = MenuPage::default();
    let area = page.scroll.areas()[0].rect;
    assert_eq!(page_at(&page, area.x - 1, area.y), None);

    for section in &SECTIONS {
        for row in section.pages.chunks(COLUMNS) {
            let first = row[0];
            let offset = i32::from(page.scroll.areas()[0].offset);
            let rect = layout(&page)
                .rect(first.code() as u16 + 1)
                .expect("the page is listed");
            scroll_to(&mut page, rect.y + rect.h / 2 + offset);

            for (index, &expected) in row.iter().enumerate() {
                let rect = layout(&page)
                    .rect(expected.code() as u16 + 1)
                    .expect("the page is listed");
                let x = rect.x + rect.w / 2;
                let y = rect.y + rect.h / 2;
                assert_eq!(page_at(&page, x, y), Some(expected), "{expected:?}");
                assert_eq!(
                    page_at(&page, x, rect.bottom()),
                    None,
                    "the row pitch leaves air under {expected:?}"
                );
                if index + 1 < row.len() {
                    assert_eq!(
                        page_at(&page, rect.right() + i32::from(GAP) / 2, y),
                        None,
                        "the gap after {expected:?}"
                    );
                }
            }

            let last = row[row.len() - 1];
            let rect = layout(&page)
                .rect(last.code() as u16 + 1)
                .expect("the page is listed");
            let y = rect.y + rect.h / 2;
            for step in 1..=COLUMNS - row.len() {
                let x = rect.right()
                    + i32::from(GAP)
                    + i32::from(BUTTON_W) * (step as i32 - 1)
                    + i32::from(BUTTON_W) / 2;
                assert_eq!(
                    page_at(&page, x, y),
                    None,
                    "column {} past {last:?} is empty",
                    row.len() + step
                );
            }
        }
    }
}

#[test]
fn a_press_that_never_moves_still_reaches_its_button() {
    let mut page = MenuPage::default();
    let wired = DeviceState {
        backed: ALL,
        ..DeviceState::default()
    };
    let offset = i32::from(page.scroll.areas()[0].offset);
    let rect = layout(&page)
        .rect(PageId::Env.code() as u16 + 1)
        .expect("`Env` is listed");
    scroll_to(&mut page, rect.y + rect.h / 2 + offset);
    let (x, y) = page
        .button_centre(&layout(&page), PageId::Env)
        .expect("`Env` is listed");
    let layout = layout(&page);
    assert_eq!(
        page.on_input(&op(GestureEvent::Press { id: 0, x, y }), &wired, &layout,),
        None,
        "a press is remembered, not answered"
    );
    assert_eq!(
        page.on_input(&tap(x, y), &wired, &layout),
        Some(BusinessIntent::Menu(MenuIntent::Choose {
            page: PageId::Env.code()
        })),
        "a tap is press then tap on the wire; the press must not swallow it"
    );
}

#[test]
fn a_page_the_board_cannot_back_is_listed_but_does_not_navigate() {
    let mut page = MenuPage::default();
    let layout = layout(&page);
    let (x, y) = page
        .button_centre(&layout, PageId::Camera)
        .expect("`Camera` is listed");
    assert_eq!(
        page.on_input(&tap(x, y), &DeviceState::default(), &layout),
        None
    );
    let wired = DeviceState {
        backed: ALL,
        ..DeviceState::default()
    };
    assert_eq!(
        page.on_input(&tap(x, y), &wired, &layout),
        Some(BusinessIntent::Menu(MenuIntent::Choose {
            page: PageId::Camera.code()
        }))
    );
}

#[test]
fn every_name_fits_a_button() {
    let metrics = Metrics::at(12);
    for page in PageId::ALL {
        for lang in Lang::ALL {
            let name = page_name(page).bytes(*lang);
            let width = metrics.measure(name);
            assert!(
                width <= usize::try_from(BUTTON_W - 12).unwrap(),
                "{page:?} in {lang:?} is {width} px wide"
            );
        }
    }
}

#[test]
fn the_header_title_fits_beside_every_chip() {
    let metrics = Metrics::at(24);
    let chips = Action::ALL.len() * TOUCH_MIN + Action::ALL.len() * GAP as usize + GAP as usize;
    for lang in Lang::ALL {
        let width = metrics.measure(Msg::MenuTitle.bytes(*lang));
        assert!(
            width + chips <= usize::try_from(page::CONTENT_W).unwrap(),
            "{lang:?} title is {width} px wide"
        );
    }
}

#[test]
fn every_page_has_a_name() {
    for page in PageId::ALL {
        for lang in Lang::ALL {
            assert!(!page_name(page).bytes(*lang).is_empty(), "{page:?}");
        }
    }
}

#[test]
fn a_backed_board_prints_its_pages_and_a_bare_one_does_not() {
    let draw = |backed| {
        let mut frame = alloc::vec![0u8; PANEL_COLUMNS * CONTENT_BOTTOM * 2];
        {
            let canvas = Canvas::new(&mut frame, PANEL_COLUMNS, CONTENT_BOTTOM, None);
            let mut panel = Panel::new(canvas, PaintScreen::default());
            let snapshot = FrameSnapshot {
                backed,
                ..FrameSnapshot::default()
            };
            panel.view(&snapshot, MenuPage::view);
        }
        frame
    };
    assert_ne!(
        draw(ALL),
        draw(Backed::NONE),
        "greyed rows are the menu's point"
    );
}

#[test]
fn the_menu_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        MenuPage::view(
            &FrameSnapshot {
                lang: *lang,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        assert!(
            ui.node_count() <= MAX_NODES,
            "{lang:?}: {} nodes",
            ui.node_count()
        );
        finish(&mut ui);
        for rect in ui.rects() {
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                    && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                "{lang:?}: {rect:?} leaves the panel"
            );
        }
    }
}
