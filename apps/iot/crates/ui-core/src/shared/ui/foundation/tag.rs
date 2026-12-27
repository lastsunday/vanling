//! Tags: the numbers a page draws on a control and reads back from a finger.

/// Every tag a shared widget draws. One enum, so a duplicate value is a compile error rather
/// than a control that silently stops taking taps.
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Pager = 40,
    PagerCard = 41,
    Carousel = 42,
    CarouselCard = 43,
    PageIndicator = 44,
    Table = 60,
    Chart = 70,
    Gauge = 80,
    Keypad = 95,
    Calendar = 100,
    TreeView = 101,
    Timeline = 110,
    Wheel = 140,
    Rating = 170,
    ColorPicker = 180,
    Picker = 190,
    Heatmap = 200,
    ReorderableList = 600,
    ReorderHandle = 601,
    Keyboard = 900,
    Candidate = 901,
}

/// A control set whose values are its wire tags. `ALL` lists every variant, so a tag drawn on
/// the panel can always be decoded; a variant that is never declared (a dialog's inner targets)
/// is still legal.
pub trait Tag: Copy + PartialEq + 'static {
    const ALL: &'static [Self];

    fn tag(self) -> u16;

    fn from_tag(tag: u16) -> Option<Self>
    where
        Self: Sized,
    {
        Self::ALL.iter().copied().find(|value| value.tag() == tag)
    }
}
