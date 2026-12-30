//! The vocabulary a page declares its boxes with: lengths, edges, axes, alignment, and flow.

use super::constraints::{DP, PX, REM, Subpx};
use super::scroll::ScrollId;
use crate::ui::Rect;
use crate::ui::color::ColorId;
use crate::ui::font::Metrics;
use crate::ui::typeset;

/// A length in the unit the page states it in. Four variants, one word: the discriminant is a
/// byte and the payload two, so a fifth unit costs nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Length {
    #[default]
    Auto,
    /// Exact panel pixels.
    Px(i16),
    /// Hundredths of the container's own extent.
    Percent(i16),
    /// Device-independent pixels: 5/4 of a panel pixel on this 200 dpi glass.
    Dp(i16),
    /// Hundredths of the root text size.
    Rem(i16),
}

impl Length {
    fn fingerprint(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::Px(value) => 1 | u32::from(value as u16) << 8,
            Self::Percent(value) => 2 | u32::from(value as u16) << 8,
            Self::Dp(value) => 3 | u32::from(value as u16) << 8,
            Self::Rem(value) => 4 | u32::from(value as u16) << 8,
        }
    }

    pub const fn px(value: i16) -> Self {
        Self::Px(value)
    }

    pub const fn pct(value: i16) -> Self {
        Self::Percent(value)
    }

    pub const fn dp(value: i16) -> Self {
        Self::Dp(value)
    }

    pub const fn rem(value: i16) -> Self {
        Self::Rem(value)
    }

    pub(super) fn resolve(self, base: Subpx) -> Option<Subpx> {
        match self {
            Self::Auto => None,
            Self::Px(value) => Some(Subpx::from(value) * PX),
            Self::Percent(value) => Some(base * Subpx::from(value) / 100),
            Self::Dp(value) => Some(Subpx::from(value) * DP),
            Self::Rem(value) => Some(Subpx::from(value) * REM / 100),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

impl Edges {
    pub const fn all(value: i16) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }

    pub(super) fn horizontal(self) -> Subpx {
        (self.left as Subpx + self.right as Subpx) * PX
    }

    pub(super) fn vertical(self) -> Subpx {
        (self.top as Subpx + self.bottom as Subpx) * PX
    }

    pub(super) fn left(self) -> Subpx {
        self.left as Subpx * PX
    }

    pub(super) fn top(self) -> Subpx {
        self.top as Subpx * PX
    }
}

/// Where an absolutely positioned child sits: a side that was named, or none. `None` and
/// `Some(0)` are different answers, which is why this is not [`Edges`]. The values live in a
/// fixed array and a mask so the style stays inside its byte budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inset {
    values: [i16; 4],
    mask: u8,
}

impl Inset {
    pub(super) const NONE: Self = Self {
        values: [0; 4],
        mask: 0,
    };

    pub const fn left(self) -> Option<i16> {
        self.side(0)
    }

    pub const fn top(self) -> Option<i16> {
        self.side(1)
    }

    pub const fn right(self) -> Option<i16> {
        self.side(2)
    }

    pub const fn bottom(self) -> Option<i16> {
        self.side(3)
    }

    const fn side(self, index: usize) -> Option<i16> {
        if self.mask & (1 << index) != 0 {
            Some(self.values[index])
        } else {
            None
        }
    }

    const fn with(mut self, index: usize, value: i16) -> Self {
        self.values[index] = value;
        self.mask |= 1 << index;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    Column,
    Row,
}

/// Cross-axis placement of a flex child.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// Main-axis distribution of a flex container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Inline placement of a text run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
    /// Widens the spaces of every line but the last until it fills the box.
    Justify,
}

/// What a one-line run does when it is wider than its box: Flutter's `TextOverflow`, the half a
/// `nowrap` run can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Overflow {
    /// Cut the coverage at the box edge; the box itself never grows past what it was given.
    #[default]
    Clip,
    /// Cut at the box edge and end the visible run with an ellipsis.
    Ellipsis,
}

/// How a box arranges its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Flow {
    #[default]
    Flex,
    Wrap,
    Stack,
    Scroll,
}

/// A run's weight, on the scale the platform's fonts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Normal,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeight {
    const fn units(self) -> u16 {
        self as u16 + 1
    }

    /// Whether this weight is drawn one column wider than the face's own coverage.
    pub const fn is_heavy(self) -> bool {
        matches!(self, Self::Bold | Self::ExtraBold | Self::Black)
    }
}

/// A line drawn with the text. The bits union, so a run may carry more than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Decoration(pub u8);

impl Decoration {
    pub const NONE: Self = Self(0);
    pub const UNDERLINE: Self = Self(1);
    pub const OVERLINE: Self = Self(2);
    pub const LINE_THROUGH: Self = Self(4);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

/// How a decoration line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DecorationStyle {
    #[default]
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// Bits of [`Style::flags`], the box's on/off answers and the one gesture it owns.
mod bits {
    pub const ABSOLUTE: u8 = 1;
    pub const FILL: u8 = 1 << 1;
    pub const BORDER: u8 = 1 << 2;
    pub const COVER: u8 = 1 << 3;
    pub const SLIDE: u8 = 1 << 4;
    /// The box may take focus; a disabled box never hits.
    pub const FOCUSABLE: u8 = 1 << 6;
    pub const DISABLED: u8 = 1 << 7;
}

/// Bits of [`Style::text_flags`]. Four bits of weight, three of decoration, three of
/// decoration style, the italic bit, and three of thickness.
mod text {
    pub const WEIGHT: u16 = 0b1111;
    pub const DECORATION: u16 = 0b111 << 6;
    pub const DECORATION_STYLE: u16 = 0b111 << 9;
    pub const ITALIC: u16 = 1 << 12;
    pub const THICKNESS: u16 = 0b111 << 13;
}

/// What a span over a run may change. Metrics stay the node's: a span recolours and
/// redecorates, it never moves a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct RunStyle {
    pub color: ColorId,
    pub decoration_color: ColorId,
    pub background_color: ColorId,
    pub decoration: Decoration,
    pub decoration_style: DecorationStyle,
}

impl RunStyle {
    /// A hash of what a span paints over its bytes.
    pub(crate) fn fingerprint(self) -> u32 {
        u32::from(self.color.0)
            | u32::from(self.decoration_color.0) << 8
            | u32::from(self.background_color.0) << 16
            | u32::from(self.decoration.0) << 24
            | (self.decoration_style as u32) << 28
    }

    /// Recolours the span; the other slots keep the node's.
    pub const fn color(mut self, color: ColorId) -> Self {
        self.color = color;
        self
    }

    pub const fn decoration(mut self, decoration: Decoration) -> Self {
        self.decoration = decoration;
        self
    }

    pub const fn decoration_style(mut self, style: DecorationStyle) -> Self {
        self.decoration_style = style;
        self
    }

    pub const fn decoration_color(mut self, color: ColorId) -> Self {
        self.decoration_color = color;
        self
    }

    pub const fn background(mut self, color: ColorId) -> Self {
        self.background_color = color;
        self
    }

    /// `node` with this span's non-default slots applied.
    pub const fn over(self, mut node: Style) -> Style {
        if self.color.0 != 0 {
            node.color = self.color;
        }
        if self.decoration_color.0 != 0 {
            node.decoration_color = self.decoration_color;
        }
        if self.background_color.0 != 0 {
            node.background_color = self.background_color;
        }
        if self.decoration.0 != 0 {
            node.text_flags = (node.text_flags & !text::DECORATION)
                | (self.decoration.0 as u16) << 6
                | (self.decoration_style as u16) << 9;
        }
        node
    }
}

/// What a finger on this box means to the app: a role code and two parameters. Core only
/// carries the word; the app names the roles and reads them back from a hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interaction {
    pub role: u16,
    pub a: u16,
    pub b: u16,
}

impl Interaction {
    pub const NONE: Self = Self {
        role: 0,
        a: 0,
        b: 0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub min_height: Length,
    pub max_width: Length,
    pub max_height: Length,
    pub padding: Edges,
    pub inset: Inset,
    pub gap: i16,
    pub flow: Flow,
    pub axis: Axis,
    pub justify: Justify,
    pub align: Align,
    pub align_self: Align,
    pub align_content: Justify,
    pub grow: u16,
    pub shrink: u16,
    pub basis: Length,
    flags: u8,
    /// Stacking order among overlapping boxes: a higher value hits above a lower one, and a
    /// box with `z_index > 0` masks every lower box inside its rectangle.
    pub z_index: u8,
    pub text_align: TextAlign,
    pub nowrap: bool,
    pub overflow: Overflow,
    pub max_lines: u16,
    pub scroll_offset: i16,
    pub scroll_area: ScrollId,
    pub tag: u16,
    /// What a finger on this box means; the app names the roles.
    pub interaction: Interaction,
    /// The corner radius in px, clamped to half the box; 0 is a square corner.
    pub radius: u8,
    /// The text size in px; 0 is the root size.
    pub font_size: u8,
    /// Weight, family, decoration, decoration style, italic and thickness: see the `text` bits.
    pub text_flags: u16,
    /// The run's colour; [`ColorId::NONE`] keeps the panel's invert-the-ground default.
    pub color: ColorId,
    /// The paper behind the box, drawn before its children.
    pub background_color: ColorId,
    /// The colour of the decoration lines, when they differ from the text.
    pub decoration_color: ColorId,
}

impl Style {
    pub const fn new() -> Self {
        Self {
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_width: Length::Auto,
            max_height: Length::Auto,
            padding: Edges::all(0),
            inset: Inset::NONE,
            gap: 0,
            flow: Flow::Flex,
            axis: Axis::Column,
            justify: Justify::Start,
            align: Align::Start,
            align_self: Align::Start,
            align_content: Justify::Start,
            grow: 0,
            shrink: 0,
            basis: Length::Auto,
            flags: 0,
            z_index: 0,
            text_align: TextAlign::Start,
            nowrap: false,
            overflow: Overflow::Clip,
            max_lines: typeset::MAX_LINES as u16,
            scroll_offset: 0,
            scroll_area: ScrollId::NONE,
            tag: 0,
            interaction: Interaction::NONE,
            radius: 0,
            font_size: 0,
            text_flags: 0,
            color: ColorId::NONE,
            background_color: ColorId::NONE,
            decoration_color: ColorId::NONE,
        }
    }

    /// A hash of every field that can change a node's pixels, so a frame can repaint one box
    /// whose look moved without repainting the page. Layout differences surface in the node's
    /// rectangle instead; this covers the marks a same-sized node draws.
    pub(crate) fn fingerprint(self) -> u32 {
        const PRIME: u32 = 0x0100_0193;
        #[inline(always)]
        fn fold(hash: u32, word: u32) -> u32 {
            (hash ^ word).wrapping_mul(PRIME)
        }
        let pair = |low: i16, high: i16| u32::from(low as u16) | (u32::from(high as u16) << 16);
        let mut hash = 0x811C_9DC5;
        hash = fold(hash, self.width.fingerprint());
        hash = fold(hash, self.height.fingerprint());
        hash = fold(hash, self.min_width.fingerprint());
        hash = fold(hash, self.min_height.fingerprint());
        hash = fold(hash, self.max_width.fingerprint());
        hash = fold(hash, self.max_height.fingerprint());
        hash = fold(hash, self.basis.fingerprint());
        hash = fold(hash, pair(self.padding.left, self.padding.top));
        hash = fold(hash, pair(self.padding.right, self.padding.bottom));
        hash = fold(hash, pair(self.inset.left().unwrap_or(i16::MIN), 0));
        hash = fold(hash, pair(self.inset.top().unwrap_or(i16::MIN), 0));
        hash = fold(
            hash,
            pair(
                self.inset.right().unwrap_or(i16::MIN),
                self.inset.bottom().unwrap_or(i16::MIN),
            ),
        );
        hash = fold(
            hash,
            u32::from(self.gap as u16) | (self.flow as u32) << 16 | (self.axis as u32) << 24,
        );
        hash = fold(
            hash,
            self.justify as u32
                | (self.align as u32) << 8
                | (self.align_self as u32) << 16
                | (self.align_content as u32) << 24,
        );
        hash = fold(hash, u32::from(self.grow) | u32::from(self.shrink) << 16);
        hash = fold(
            hash,
            u32::from(self.flags)
                | u32::from(self.z_index) << 8
                | (self.text_align as u32) << 16
                | u32::from(self.nowrap) << 24,
        );
        hash = fold(
            hash,
            u32::from(self.max_lines) | u32::from(self.scroll_offset as u16) << 16,
        );
        hash = fold(
            hash,
            u32::from(self.scroll_area.0) | u32::from(self.tag) << 16,
        );
        hash = fold(
            hash,
            u32::from(self.interaction.role) | u32::from(self.interaction.a) << 16,
        );
        hash = fold(
            hash,
            u32::from(self.interaction.b) | u32::from(self.text_flags) << 16,
        );
        hash = fold(
            hash,
            (self.overflow as u32)
                | u32::from(self.radius) << 8
                | u32::from(self.font_size) << 16
                | u32::from(self.inset.mask) << 24,
        );
        hash = fold(
            hash,
            u32::from(self.color.0)
                | u32::from(self.background_color.0) << 8
                | u32::from(self.decoration_color.0) << 16,
        );
        hash
    }

    pub const fn row(mut self) -> Self {
        self.axis = Axis::Row;
        self
    }

    pub const fn column(mut self) -> Self {
        self.axis = Axis::Column;
        self
    }

    pub const fn wrap(mut self) -> Self {
        self.flow = Flow::Wrap;
        self
    }

    pub const fn stack(mut self) -> Self {
        self.flow = Flow::Stack;
        self
    }

    pub const fn scrolling(mut self) -> Self {
        self.flow = Flow::Scroll;
        self
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = Length::Px(width);
        self.height = Length::Px(height);
        self
    }

    pub const fn width(mut self, value: i16) -> Self {
        self.width = Length::Px(value);
        self
    }

    pub const fn height(mut self, value: i16) -> Self {
        self.height = Length::Px(value);
        self
    }

    pub const fn min_width(mut self, value: i16) -> Self {
        self.min_width = Length::Px(value);
        self
    }

    pub const fn max_width(mut self, value: i16) -> Self {
        self.max_width = Length::Px(value);
        self
    }

    pub const fn grow(mut self, value: u16) -> Self {
        self.grow = value;
        self
    }

    pub const fn shrink(mut self, value: u16) -> Self {
        self.shrink = value;
        self
    }

    pub const fn basis(mut self, value: i16) -> Self {
        self.basis = Length::Px(value);
        self
    }

    /// The same box setters, in the unit the caller states: a percentage of the parent, a
    /// device-independent pixel, or a multiple of the root text size.
    pub const fn width_len(mut self, value: Length) -> Self {
        self.width = value;
        self
    }

    pub const fn height_len(mut self, value: Length) -> Self {
        self.height = value;
        self
    }

    pub const fn size_len(mut self, width: Length, height: Length) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub const fn min_width_len(mut self, value: Length) -> Self {
        self.min_width = value;
        self
    }

    pub const fn max_width_len(mut self, value: Length) -> Self {
        self.max_width = value;
        self
    }

    pub const fn basis_len(mut self, value: Length) -> Self {
        self.basis = value;
        self
    }

    pub const fn pad(mut self, value: i16) -> Self {
        self.padding = Edges::all(value);
        self
    }

    pub const fn padding(mut self, left: i16, top: i16, right: i16, bottom: i16) -> Self {
        self.padding = Edges {
            left,
            top,
            right,
            bottom,
        };
        self
    }

    pub const fn gap(mut self, value: i16) -> Self {
        self.gap = value;
        self
    }

    pub const fn center(mut self) -> Self {
        self.justify = Justify::Center;
        self.align = Align::Center;
        self
    }

    pub const fn middle(mut self) -> Self {
        self.align = Align::Center;
        self
    }

    pub const fn stretch(mut self) -> Self {
        self.align = Align::Stretch;
        self
    }

    pub const fn end(mut self) -> Self {
        self.align = Align::End;
        self
    }

    pub const fn between(mut self) -> Self {
        self.justify = Justify::SpaceBetween;
        self
    }

    pub const fn content(mut self, value: Justify) -> Self {
        self.align_content = value;
        self
    }

    pub const fn absolute(mut self) -> Self {
        self.flags |= bits::ABSOLUTE;
        self
    }

    pub const fn is_absolute(self) -> bool {
        self.flags & bits::ABSOLUTE != 0
    }

    /// Pins the box to `rect` in panel pixels.
    pub const fn at(self, rect: Rect) -> Self {
        self.absolute()
            .left(rect.x as i16)
            .top(rect.y as i16)
            .width(rect.w as i16)
            .height(rect.h as i16)
    }

    pub const fn left(mut self, value: i16) -> Self {
        self.inset = self.inset.with(0, value);
        self
    }

    pub const fn top(mut self, value: i16) -> Self {
        self.inset = self.inset.with(1, value);
        self
    }

    pub const fn right(mut self, value: i16) -> Self {
        self.inset = self.inset.with(2, value);
        self
    }

    pub const fn bottom(mut self, value: i16) -> Self {
        self.inset = self.inset.with(3, value);
        self
    }

    pub const fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = align;
        self
    }

    pub const fn nowrap(mut self) -> Self {
        self.nowrap = true;
        self
    }

    pub const fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// One line that says it was cut: a label in a cell it cannot grow out of.
    pub const fn ellipsis(mut self) -> Self {
        self.nowrap = true;
        self.overflow = Overflow::Ellipsis;
        self
    }

    pub const fn lines(mut self, value: u16) -> Self {
        self.max_lines = value;
        self
    }

    /// How far a scroll box's content is shifted against its main axis.
    pub const fn scroll_offset(mut self, value: i16) -> Self {
        self.scroll_offset = value;
        self
    }

    /// Names a scroll box so layout reports its rectangle and travel.
    pub const fn scroll_area(mut self, area: ScrollId) -> Self {
        self.scroll_area = area;
        self
    }

    pub const fn tag(mut self, value: u16) -> Self {
        self.tag = value;
        self
    }

    /// Declares what a finger on this box means: an app-named role and its two parameters.
    pub const fn interact(mut self, role: u16, a: u16, b: u16) -> Self {
        self.interaction = Interaction { role, a, b };
        self
    }

    /// Marks the box as one a sideways drag belongs to, so the gallery hands the drag to the
    /// page instead of scrolling the box under the finger.
    pub const fn slide(mut self) -> Self {
        self.flags |= bits::SLIDE;
        self
    }

    pub const fn slides(self) -> bool {
        self.flags & bits::SLIDE != 0
    }

    /// Paints the box's own paper: the ground turned over, under everything inside it.
    pub const fn filled(mut self) -> Self {
        self.flags |= bits::FILL;
        self
    }

    pub const fn has_fill(self) -> bool {
        self.flags & bits::FILL != 0
    }

    /// Draws a one-pixel outline around the box.
    pub const fn bordered(mut self) -> Self {
        self.flags |= bits::BORDER;
        self
    }

    pub const fn has_border(self) -> bool {
        self.flags & bits::BORDER != 0
    }

    /// Declares that the node paints every pixel of its rectangle, whatever is under it. A
    /// partial frame then skips the nodes this one hides, and a custom leaf that fills its own
    /// surface is the usual caller.
    pub const fn cover(mut self) -> Self {
        self.flags |= bits::COVER;
        self
    }

    pub(crate) const fn covers(self) -> bool {
        self.flags & bits::COVER != 0
    }

    /// Lifts the box to `index`: a point inside it hits this box before any lower one, and a
    /// box above the page keeps everything below it out of reach.
    pub const fn z_index(mut self, index: u8) -> Self {
        self.z_index = index;
        self
    }

    /// Declares that the box can take focus.
    pub const fn focusable(mut self) -> Self {
        self.flags |= bits::FOCUSABLE;
        self
    }

    pub const fn is_focusable(self) -> bool {
        self.flags & bits::FOCUSABLE != 0
    }

    /// Declares the box unavailable: a disabled tagged box is not a hit target.
    pub const fn disabled(mut self) -> Self {
        self.flags |= bits::DISABLED;
        self
    }

    pub const fn is_disabled(self) -> bool {
        self.flags & bits::DISABLED != 0
    }

    /// Rounds the box's painted corners, clamped to half the shorter side and to 16 px, so a
    /// 24 px box written as `12` is a circle. Children are not clipped to it.
    pub const fn radius(mut self, px: u8) -> Self {
        self.radius = px;
        self
    }

    /// Paints the run in `color` instead of the ground turned over.
    pub const fn color(mut self, color: ColorId) -> Self {
        self.color = color;
        self
    }

    /// Lays this colour down behind the box before anything inside it is drawn.
    pub const fn background(mut self, color: ColorId) -> Self {
        self.background_color = color;
        self
    }

    /// Sets the run's size. A length the panel cannot resolve (`Auto`, a percentage of an
    /// unknown parent) falls back to the root size.
    pub const fn font_size(mut self, size: Length) -> Self {
        self.font_size = size_px(size);
        self
    }

    pub const fn font_weight(mut self, weight: FontWeight) -> Self {
        self.text_flags = (self.text_flags & !text::WEIGHT) | weight.units();
        self
    }

    pub const fn decoration(mut self, decoration: Decoration) -> Self {
        self.text_flags = (self.text_flags & !text::DECORATION) | (decoration.0 as u16) << 6;
        self
    }

    pub const fn underline(self) -> Self {
        self.decoration(Decoration::UNDERLINE)
    }

    pub const fn overline(self) -> Self {
        self.decoration(Decoration::OVERLINE)
    }

    pub const fn line_through(self) -> Self {
        self.decoration(Decoration::LINE_THROUGH)
    }

    pub const fn decoration_style(mut self, style: DecorationStyle) -> Self {
        self.text_flags = (self.text_flags & !text::DECORATION_STYLE) | (style as u16) << 9;
        self
    }

    pub const fn italic(mut self) -> Self {
        self.text_flags |= text::ITALIC;
        self
    }

    /// The decoration's thickness in px; 0 keeps the 1 px default.
    pub const fn decoration_thickness(mut self, px: u8) -> Self {
        let px = if px > 7 { 7 } else { px };
        self.text_flags = (self.text_flags & !text::THICKNESS) | (px as u16) << 13;
        self
    }

    pub const fn metrics(&self) -> Metrics {
        Metrics::at(self.font_size as u16)
    }

    pub const fn weight(&self) -> FontWeight {
        match self.text_flags & text::WEIGHT {
            1 => FontWeight::Thin,
            2 => FontWeight::ExtraLight,
            3 => FontWeight::Light,
            5 => FontWeight::Medium,
            6 => FontWeight::SemiBold,
            7 => FontWeight::Bold,
            8 => FontWeight::ExtraBold,
            9 => FontWeight::Black,
            _ => FontWeight::Normal,
        }
    }

    pub const fn decorations(&self) -> Decoration {
        Decoration(((self.text_flags & text::DECORATION) >> 6) as u8)
    }

    pub const fn decoration_style_of(&self) -> DecorationStyle {
        match (self.text_flags & text::DECORATION_STYLE) >> 9 {
            1 => DecorationStyle::Double,
            2 => DecorationStyle::Dotted,
            3 => DecorationStyle::Dashed,
            4 => DecorationStyle::Wavy,
            _ => DecorationStyle::Solid,
        }
    }

    pub const fn thick(&self) -> u8 {
        let px = ((self.text_flags & text::THICKNESS) >> 13) as u8;
        if px == 0 { 1 } else { px }
    }

    pub const fn is_italic(&self) -> bool {
        self.text_flags & text::ITALIC != 0
    }
}

/// The px a size length resolves to; `Auto` and percentages of an unknown parent fall back to
/// the root size.
const fn size_px(size: Length) -> u8 {
    let px = match size {
        Length::Auto => 0,
        Length::Px(px) => px as i32,
        Length::Dp(dp) => dp as i32 * 5 / 4,
        Length::Percent(pct) => pct as i32 * Metrics::ROOT as i32 / 100,
        Length::Rem(rem) => rem as i32 * Metrics::ROOT as i32 / 100,
    };
    if px < 1 {
        Metrics::ROOT
    } else if px > u8::MAX as i32 {
        u8::MAX
    } else {
        px as u8
    }
}

#[cfg(test)]
mod tests {
    use super::super::constraints::{DP, PX, REM};
    use super::*;

    #[test]
    fn the_length_setters_keep_the_unit_they_were_given() {
        let style = Style::new()
            .width_len(Length::Percent(50))
            .height_len(Length::Dp(44))
            .basis_len(Length::Rem(200));
        assert_eq!(style.width, Length::Percent(50));
        assert_eq!(style.height, Length::Dp(44));
        assert_eq!(style.basis, Length::Rem(200));
        assert_eq!(style.width.resolve(200 * PX), Some(100 * PX));
        assert_eq!(style.height.resolve(0), Some(44 * DP));
        assert_eq!(style.basis.resolve(0), Some(2 * REM));
    }
}
