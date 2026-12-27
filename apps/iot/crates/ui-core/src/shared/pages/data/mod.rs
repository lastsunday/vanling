//! The data-widget page: four tabular forms, a sliding row, and the overlay family.

pub use crate::ui::{Children, Row, Text};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::BusinessIntent;
pub use crate::shared::model::DeviceState;
pub use crate::shared::page::{self, Caption, Scaffold, Section};
pub use crate::shared::snapshot::{DataSnapshot, PageContext, PageSnapshot};
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::foundation::theme::ButtonKind;
pub use crate::shared::ui::interaction::controller::Controller;
pub use crate::shared::ui::interaction::overlay;
pub use crate::shared::ui::widgets::{
    Button, Card, Cascader, Chip, CodeBlock, ContextMenu, DataTable, Descriptions, Dialog,
    EmptyState, EmptyTone, Grid, Markdown, PopupMenu, Reveal, Sheet, SwipeRow, Table, TreeTable,
    dialog, popup_menu, sheet, table,
};

pub use crate::shared::pages::layer::{LocalPage, ScrollPage, Service};

/// The page's own controls; the marks and overlay rows name their own slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    Swipe = 1,
    Empty,
    Retry,
    DialogOpen,
    MenuOpen,
    SheetOpen,
    Dismiss,
    /// One whole-panel overlay, tagged so a point on it lands here rather than on the page
    /// under it. The family turns the point into an item.
    MenuCard,
    SheetCard,
    DialogCard,
    ContextOpen,
    ContextCard,
    DataTable,
    Tree,
    Casc0A,
    Casc0B,
    Casc1A,
    Casc1B,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Swipe,
        Self::Empty,
        Self::Retry,
        Self::DialogOpen,
        Self::MenuOpen,
        Self::SheetOpen,
        Self::Dismiss,
        Self::MenuCard,
        Self::SheetCard,
        Self::DialogCard,
        Self::ContextOpen,
        Self::ContextCard,
        Self::DataTable,
        Self::Tree,
        Self::Casc0A,
        Self::Casc0B,
        Self::Casc1A,
        Self::Casc1B,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

pub const MENU_ITEMS: [Msg; 3] = [Msg::Name, Msg::Mail, Msg::Save];
pub const CASCADE: [&[u16]; 2] = [
    &[Action::Casc0A as u16, Action::Casc0B as u16],
    &[Action::Casc1A as u16, Action::Casc1B as u16],
];
pub const PICKS: [[u8; 2]; 4] = [[0, 0], [1, 0], [0, 1], [1, 1]];
pub const TREE: [(u8, &[u8], &[u8]); 3] = [
    (0, b"root", b"42"),
    (1, b"leaf", b"12"),
    (1, b"stem", b"30"),
];
pub const SHEET_ROWS: [Msg; 2] = [Msg::Name, Msg::Mail];

pub fn menu_item(index: u8, lang: Lang) -> &'static [u8] {
    MENU_ITEMS[usize::from(index).min(MENU_ITEMS.len() - 1)].bytes(lang)
}

pub fn sheet_row(index: u8, lang: Lang) -> &'static [u8] {
    SHEET_ROWS[usize::from(index).min(SHEET_ROWS.len() - 1)].bytes(lang)
}

pub const COL_A: &[&[u8]] = &[b"one", b"two"];
pub const COL_B: &[&[u8]] = &[b"red", b"blue"];
pub const COLUMNS: &[&[&[u8]]] = &[COL_A, COL_B];
pub const CODE: [&[u8]; 2] = [b"let a = 1;", b"let b = 2;"];
pub const COPY: &[u8] = b"# Title\n\n- one\n> quote\n```\ncode\n```\nbody";
pub const GRID: [&[u8]; 4] = [b"one", b"two", b"three", b"four"];
pub const CELLS: [&[u8]; 3] = [b"CPU", b"MEM", b"NET"];
pub const ROWS: [[&[u8]; 3]; 4] = [
    [b"12", b"40%", b"up"],
    [b"13", b"42%", b"up"],
    [b"14", b"38%", b"idle"],
    [b"15", b"51%", b"dn"],
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataBody {
    pub reveal: Reveal,
    pub menu: overlay::State,
    pub sheet: overlay::State,
    pub dialog: overlay::State,
    pub context: overlay::State,
    pub context_item: u8,
    pub view: DataSnapshot,
}

pub type DataPage = ScrollPage<DataBody, 1>;

impl Default for DataBody {
    fn default() -> Self {
        Self {
            reveal: Reveal::new(Action::Swipe.tag()),
            menu: overlay::State::new(Action::MenuOpen.tag(), Action::Dismiss.tag()),
            sheet: overlay::State::new(Action::SheetOpen.tag(), Action::Dismiss.tag()),
            dialog: overlay::State::new(Action::DialogOpen.tag(), dialog::CANCEL),
            context: overlay::State::new(Action::ContextOpen.tag(), Action::Dismiss.tag()),
            context_item: 0,
            view: DataSnapshot::default(),
        }
    }
}

impl DataBody {
    pub fn snapshot(&self) -> DataSnapshot {
        DataSnapshot {
            reveal: self.reveal.offset(),
            dialog: self.dialog.open(),
            menu_open: self.menu.open(),
            sheet_open: self.sheet.open(),
            menu_anchor: self.menu.anchor(),
            context_open: self.context.open(),
            context_anchor: self.context.anchor(),
            context_item: self.context_item,
            ..self.view
        }
    }

    pub fn tap(&mut self, tag: u16, value: u16) {
        match tag {
            table::TAG if usize::from(value) < ROWS.len() => {
                self.view.table = Some(u8::try_from(value).unwrap_or(0));
            }
            _ if tag == Action::DataTable.tag() && usize::from(value) < ROWS.len() => {
                self.view.data = Some(u8::try_from(value).unwrap_or(0));
            }
            _ if tag == Action::Tree.tag() && usize::from(value) < TREE.len() => {
                self.view.tree = Some(u8::try_from(value).unwrap_or(0));
            }
            t if t == Action::Casc0A.tag() => self.view.picks[0] = 0,
            t if t == Action::Casc0B.tag() => self.view.picks[0] = 1,
            t if t == Action::Casc1A.tag() => self.view.picks[1] = 0,
            t if t == Action::Casc1B.tag() => self.view.picks[1] = 1,
            _ if tag == Action::ContextCard.tag() => {
                self.context_item = u8::try_from(value).unwrap_or(0);
                self.context.close();
            }
            popup_menu::ITEM => {
                self.view.menu = u8::try_from(value).unwrap_or(0);
                self.menu.close();
            }
            sheet::ROW => {
                self.view.sheet = u8::try_from(value).unwrap_or(0);
                self.sheet.close();
            }
            dialog::OK | dialog::CANCEL => self.dialog.close(),
            _ => {
                if let Some(action) = Action::from_tag(tag) {
                    self.tap_action(action);
                }
            }
        }
    }

    pub fn tap_action(&mut self, action: Action) {
        match action {
            Action::Swipe => self.reveal.toggle(),
            Action::Empty => {
                self.view.empty = match self.view.empty {
                    EmptyTone::Empty => EmptyTone::Error,
                    EmptyTone::Error => EmptyTone::Success,
                    EmptyTone::Success => EmptyTone::Warning,
                    EmptyTone::Warning => EmptyTone::Empty,
                };
            }
            Action::Retry => self.view.empty = EmptyTone::Empty,
            // The trigger and dismiss tags belong to the overlay states.
            Action::DialogOpen | Action::MenuOpen | Action::SheetOpen | Action::Dismiss => {}
            // The card tags are hit targets only: `fresh` turns the point into an item.
            Action::MenuCard | Action::SheetCard | Action::DialogCard | Action::ContextCard => {}
            Action::ContextOpen
            | Action::DataTable
            | Action::Tree
            | Action::Casc0A
            | Action::Casc0B
            | Action::Casc1A
            | Action::Casc1B => {}
        }
    }
}

impl Service for DataBody {}

impl LocalPage for DataBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (
            &mut self.reveal,
            &mut self.menu,
            &mut self.sheet,
            &mut self.dialog,
            &mut self.context,
        )
    }

    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        self.tap(tag, value);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.data = self.snapshot();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.data;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        (
            Scaffold::new(
                t(Msg::DataTitle),
                snapshot.pages.scroll.first(),
                page_body(w, lang),
            ),
            PopupMenu::new(MENU_ITEMS.map(t), w.menu)
                .open(w.menu_open)
                .anchor(w.menu_anchor)
                .tag(Action::MenuCard.tag())
                .dismiss(Action::Dismiss.tag()),
            Sheet::new(t(Msg::SortBy), SHEET_ROWS.map(t), w.sheet)
                .open(w.sheet_open)
                .tag(Action::SheetCard.tag())
                .dismiss(Action::Dismiss.tag()),
            Dialog::new(
                t(Msg::Confirm),
                t(Msg::DialogBody),
                t(Msg::Ok),
                t(Msg::Cancel),
            )
            .open(w.dialog)
            .tag(Action::DialogCard.tag()),
            ContextMenu::new(MENU_ITEMS.map(t))
                .open(w.context_open)
                .at(60, w.context_anchor)
                .tag(Action::ContextCard.tag())
                .dismiss(Action::Dismiss.tag()),
        )
    }
}

pub fn page_body(w: DataSnapshot, lang: Lang) -> impl Children {
    (
        tables(w, lang),
        content(w, lang),
        states(w, lang),
        overlay_triggers(w, lang),
    )
}

pub fn tables(w: DataSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    (
        Caption::new(t(Msg::CapTable)),
        Table::new(CELLS, ROWS).selected(w.table).fill(),
        Caption::new(t(Msg::CapDataTable)),
        DataTable::new(CELLS, &ROWS)
            .selected(w.data)
            .tag(Action::DataTable.tag())
            .fill(),
        Caption::new(t(Msg::CapTreeTable)),
        TreeTable::new(&TREE)
            .selected(w.tree)
            .tag(Action::Tree.tag())
            .fill(),
        Caption::new(t(Msg::CapCascader)),
        Cascader::new(
            COLUMNS,
            &PICKS[(w.picks[0] & 1) as usize | ((w.picks[1] & 1) as usize * 2)],
        )
        .tags(&CASCADE)
        .fill(),
    )
}

pub fn content(w: DataSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    (
        Caption::new(t(Msg::CapCode)),
        CodeBlock::new(&CODE).fill(),
        Caption::new(t(Msg::CapMarkdown)),
        Markdown::new(COPY).fill(),
        Caption::new(t(Msg::CapContext)),
        Button::new(t(Msg::MenuTitle))
            .kind(ButtonKind::Outlined)
            .tag(Action::ContextOpen.tag())
            .fill(),
        Row::new(
            page::FIELD,
            (
                Text::new(t(Msg::MenuTitle), page::RUN),
                Text::new(menu_item(w.context_item, lang), page::RUN),
            ),
        ),
        Caption::new(b"Grid"),
        Grid::new(4, 76, &GRID, Chip::new),
    )
}

pub fn states(w: DataSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    (
        Caption::new(t(Msg::CapSwipe)),
        SwipeRow::new(t(Msg::Row), t(Msg::Detail), '#')
            .reveal(w.reveal)
            .action(t(Msg::Delete))
            .tag(Action::Swipe.tag())
            .fill(),
        Caption::new(t(Msg::CapEmpty)),
        EmptyState::new(t(Msg::Empty), t(Msg::TapRetry))
            .tone(w.empty)
            .action(t(Msg::Ok), Action::Retry.tag())
            .tag(Action::Empty.tag())
            .fill(),
        Caption::new(t(Msg::CapCard)),
        Card::new(
            t(Msg::Details),
            Descriptions::new([
                (t(Msg::Name), b"VANLING"),
                (t(Msg::Mail), b"PANEL"),
                (t(Msg::Date), b"12-06"),
            ]),
        )
        .fill(),
    )
}

pub fn overlay_triggers(w: DataSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    (
        Section::new(t(Msg::SectionOverlay)),
        Caption::new(t(Msg::CapDialog)),
        Button::new(t(Msg::Dialog))
            .tag(Action::DialogOpen.tag())
            .fill(),
        Caption::new(t(Msg::CapMenu)),
        Button::new(t(Msg::MenuTitle))
            .kind(ButtonKind::Outlined)
            .tag(Action::MenuOpen.tag())
            .fill(),
        Row::new(
            page::FIELD,
            (
                Text::new(t(Msg::MenuTitle), page::RUN),
                Text::new(menu_item(w.menu, lang), page::RUN),
            ),
        ),
        Caption::new(t(Msg::CapSheet)),
        Button::new(t(Msg::SortBy))
            .kind(ButtonKind::Outlined)
            .tag(Action::SheetOpen.tag())
            .fill(),
        Row::new(
            page::FIELD,
            (
                Text::new(t(Msg::SortBy), page::RUN),
                Text::new(sheet_row(w.sheet, lang), page::RUN),
            ),
        ),
    )
}
