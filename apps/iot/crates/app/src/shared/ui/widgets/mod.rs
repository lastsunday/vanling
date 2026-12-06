//! Every reusable widget, one file each; painting goes through [`paint`].

pub mod accordion;
pub mod app_bar;
pub mod banner;
pub mod calendar;
pub mod card;
pub mod carousel;
pub mod chart;
pub mod color_picker;
pub mod date_picker;
pub mod descriptions;
pub mod dialog;
pub mod empty_state;
pub mod filter_chips;
pub mod form;
pub mod gauge;
pub mod heatmap;
pub mod keypad;
pub mod loading_overlay;
pub mod navigation_bar;
pub mod number_field;
pub mod page_indicator;
pub mod pager;
pub mod picker;
pub mod popup_menu;
pub mod rating;
pub mod reorderable_list;
pub mod search_field;
pub mod segmented;
pub mod sheet;
pub mod skeleton;
pub mod stepper;
pub mod swipe_action;
pub mod table;
pub mod tabs;
pub mod time_picker;
pub mod timeline;
pub mod toast;
pub mod tree_view;
pub mod wheel;

pub mod avatar;
pub mod badge;
pub mod button;
pub mod candidates;
pub mod chip;
pub mod divider;
pub mod field;
pub mod icon_button;
pub mod indicator;
pub mod keyboard;
pub mod list;
pub mod list_tile;
pub mod marquee;
pub mod progress;
pub mod selectable;
pub mod selection_bar;
pub mod slider;
pub mod sparkline;
pub mod spinner;
pub mod toggle;
pub mod tooltip;

pub use self::accordion::Accordion;
pub use self::app_bar::AppBar;
pub use self::avatar::Avatar;
pub use self::badge::{Badge, Tone, Variant};
pub use self::banner::Banner;
pub use self::button::Button;
pub use self::candidates::CandidateStrip;
pub use self::card::Card;
pub use self::carousel::{Carousel, CarouselState};
pub use self::chart::Chart;
pub use self::chip::Chip;
pub use self::color_picker::{Picker, Sample};
pub use self::descriptions::Descriptions;
pub use self::dialog::{Dialog, action_at as dialog_action_at};
pub use self::divider::Divider;
pub use self::empty_state::{EmptyState, Tone as EmptyTone};
pub use self::field::{Select, TextField};
pub use self::filter_chips::FilterChips;
pub use self::form::FormField;
pub use self::gauge::Gauge;
pub use self::heatmap::Heatmap;
pub use self::icon_button::IconButton;
pub use self::indicator::Indicator;
pub use self::keypad::{Keypad, KeypadState};
pub use self::list_tile::ListTile;
pub use self::loading_overlay::LoadingOverlay;
pub use self::marquee::Marquee;
pub use self::navigation_bar::NavigationBar;
pub use self::number_field::NumberField;
pub use self::page_indicator as dots;
pub use self::page_indicator::PageIndicator;
pub use self::pager::{Card as PagerCard, Pager, PagerState};
pub use self::popup_menu::PopupMenu;
pub use self::progress::{ProgressBar, ProgressRing};
pub use self::reorderable_list::{ReorderState, ReorderableList};
pub use self::search_field::SearchField;
pub use self::segmented::Segmented;
pub use self::selectable::SelectableText;
pub use self::selection_bar::{CopyBar, SelectionAction, SelectionBar, SelectionHandles};
pub use self::sheet::{Edge as SheetEdge, Sheet};
pub use self::skeleton::Skeleton;
pub use self::slider::{Slider, SliderState};
pub use self::sparkline::Sparkline;
pub use self::spinner::Spinner;
pub use self::stepper::Stepper;
pub use self::swipe_action::{REVEAL_MAX, Reveal, SwipeAction, SwipeRow};
pub use self::table::Table;
pub use self::tabs::Tabs;
pub use self::timeline::{Entry as TimelineEntry, Timeline};
pub use self::toast::{Toast, Tone as ToastTone};
pub use self::toggle::{Checkbox, Radio, Switch};
pub use self::tooltip::Tooltip;
pub use self::tree_view::{Row as TreeRow, TreeView};
pub use self::wheel::{Labels, WheelState, WheelViewData};

use iot_core::ui::panel;
use iot_core::ui::{Canvas, NodeId, Rect, Screen, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

/// A self-painted leaf as a value: [`Ui::custom`] without the call.
pub struct Paint<F> {
    style: Style,
    draw: F,
}

impl<F> Paint<F>
where
    F: for<'c> Fn(&mut Canvas<'c>, Rect, Screen),
{
    pub const fn new(style: Style, draw: F) -> Self {
        Self { style, draw }
    }
}

impl<F> Widget for Paint<F>
where
    F: for<'c> Fn(&mut Canvas<'c>, Rect, Screen) + 'static,
{
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.custom(self.style, self.draw)
    }
}

/// The full panel a modal layer covers.
pub const OVERLAY: Rect = Rect::new(
    0,
    0,
    panel::PANEL_COLUMNS as i32,
    panel::CONTENT_BOTTOM as i32,
);

/// A modal layer's style: its tag and role apply only while it is up, so a closed overlay is
/// a backdrop that answers no hit.
pub fn layer(open: bool, z: u8, tag: u16, role: u16, a: u16, b: u16) -> Style {
    if open {
        Style::new()
            .at(OVERLAY)
            .z_index(z)
            .tag(tag)
            .interact(role, a, b)
    } else {
        Style::new().at(OVERLAY)
    }
}

/// A self-painted leaf that reads the frame's palette: [`Ui::custom`] with the lookup done
/// once, so no page writes `Theme::of` inside a painter.
pub fn paint<'s>(
    ui: &mut Ui<'_, 's>,
    style: Style,
    draw: impl for<'c> Fn(&mut Canvas<'c>, Rect, &'static Theme) + 's,
) -> NodeId {
    ui.custom(style, move |canvas, rect, screen| {
        draw(canvas, rect, Theme::of(screen.theme))
    })
}

/// [`paint`] with the leaf's fingerprint.
pub fn paint_state<'s>(
    ui: &mut Ui<'_, 's>,
    style: Style,
    state: u32,
    draw: impl for<'c> Fn(&mut Canvas<'c>, Rect, &'static Theme) + 's,
) -> NodeId {
    ui.custom_state(style, state, move |canvas, rect, screen| {
        draw(canvas, rect, Theme::of(screen.theme))
    })
}
