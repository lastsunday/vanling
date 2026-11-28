//! The basic widget set: one file per component, every one within five nodes.

pub mod accordion;
pub mod app_bar;
pub mod banner;
pub mod calendar;
pub mod carousel;
pub mod chart;
pub mod color_picker;
pub mod date_picker;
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
pub mod chip;
pub mod divider;
pub mod field;
pub mod icon_button;
pub mod indicator;
pub mod list_tile;
pub mod progress;
pub mod slider;
pub mod spinner;
pub mod toggle;
pub mod tooltip;

use iot_core::ui::PAINTS;

/// The leaves a planner-sized page paints each own a distinct slot, and the dialog's four
/// columns follow them.
const _: () = assert!(
    calendar::PAINT_SLOT < wheel::PAINT_SLOT
        && wheel::PAINT_SLOT < rating::PAINT_SLOT
        && rating::PAINT_SLOT < color_picker::PAINT_SLOT
        && color_picker::PAINT_SLOT < picker::SLOT
        && picker::COLUMN as usize + 3 <= PAINTS
);

pub use self::accordion::Accordion;
pub use self::app_bar::AppBar;
pub use self::avatar::Avatar;
pub use self::badge::{Badge, Tone, Variant};
pub use self::banner::Banner;
pub use self::button::Button;
pub use self::carousel::Carousel;
pub use self::chip::Chip;
pub use self::color_picker::{Picker, Sample};
pub use self::dialog::{Dialog, action_at as dialog_action_at};
pub use self::divider::Divider;
pub use self::empty_state::{EmptyState, Tone as EmptyTone};
pub use self::field::{Select, TextField};
pub use self::filter_chips::FilterChips;
pub use self::form::FormField;
pub use self::heatmap::Heatmap;
pub use self::icon_button::IconButton;
pub use self::indicator::Indicator;
pub use self::keypad::Keypad;
pub use self::list_tile::ListTile;
pub use self::loading_overlay::LoadingOverlay;
pub use self::navigation_bar::NavigationBar;
pub use self::number_field::NumberField;
pub use self::page_indicator as dots;
pub use self::pager::{Card as PagerCard, Pager};
pub use self::popup_menu::PopupMenu;
pub use self::progress::ProgressBar;
pub use self::reorderable_list::ReorderableList;
pub use self::search_field::SearchField;
pub use self::segmented::Segmented;
pub use self::sheet::{Edge as SheetEdge, Sheet};
pub use self::skeleton::Skeleton;
pub use self::slider::Slider;
pub use self::spinner::Spinner;
pub use self::stepper::Stepper;
pub use self::swipe_action::{REVEAL_MAX, SwipeAction};
pub use self::table::Table;
pub use self::tabs::Tabs;
pub use self::timeline::{Entry as TimelineEntry, Timeline};
pub use self::toast::Toast;
pub use self::toggle::{Checkbox, Radio, Switch};
pub use self::tooltip::Tooltip;
pub use self::tree_view::{Row as TreeRow, TreeView};
pub use self::wheel::{Labels, WheelState, WheelView};
