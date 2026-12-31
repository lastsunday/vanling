//! What a laid-out declaration hands the next input: the rectangles a hit test reads, kept
//! after the frame that produced them is gone.

use super::MAX_SCROLL_AREAS;
use super::Tree;
use super::node::{NONE, NodeId};
use super::scroll::{ScrollId, ScrollInfo};
use super::style::Interaction;
use crate::ui::{Rect, Viewport};

/// The leaves a page paints itself; one slot each, so a hit test can find them. The chart
/// gallery's fourteen plus its scroll bar is the widest at fifteen; one slot stays spare.
pub const PAINTS: usize = 16;

/// The tags one declaration can report; the widgets page is static and Env can carry a trigger
/// for every channel on eight chips.
pub const MAX_TAGS: usize = 64;

/// The control under a panel point: `slide` says a sideways drag belongs to the box, not the
/// scroll region it sits in, and `clip` names that region when the box hangs out of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub tag: u16,
    pub slide: bool,
    pub z_index: u8,
    pub rect: Rect,
    pub interaction: Interaction,
    clip: u8,
}

impl Hit {
    const NONE: Self = Self {
        tag: 0,
        slide: false,
        z_index: 0,
        rect: Rect::new(0, 0, 0, 0),
        interaction: Interaction::NONE,
        clip: 0,
    };
}

/// A frame's geometry, in panel pixels: layout has already applied the scroll offsets, so a
/// hit test adds nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    page: u8,
    hits: [Hit; MAX_TAGS],
    hit_count: u8,
    scrolls: [ScrollInfo; MAX_SCROLL_AREAS],
    viewport: Viewport,
}

impl Default for Layout {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Layout {
    /// No page carries this code, so geometry from before the first paint never matches.
    pub const EMPTY: Self = Self {
        page: u8::MAX,
        hits: [Hit::NONE; MAX_TAGS],
        hit_count: 0,
        scrolls: [ScrollInfo {
            id: ScrollId::NONE,
            rect: Rect::new(0, 0, 0, 0),
            offset: 0,
            content: 0,
            viewport: 0,
        }; MAX_SCROLL_AREAS],
        viewport: Viewport::new(320, 228, 12),
    };

    /// The page this geometry belongs to; a page turn must not leave the old one readable.
    pub const fn page(self) -> u8 {
        self.page
    }

    pub fn set_page(&mut self, page: u8) {
        self.page = page;
    }

    /// The dynamic viewport this geometry was laid out in.
    pub const fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    /// Where the node tagged `tag` sits; the last declaration wins, the one drawn on top.
    pub fn rect(&self, tag: u16) -> Option<Rect> {
        self.lookup(tag).map(|hit| hit.rect)
    }

    fn lookup(&self, tag: u16) -> Option<Hit> {
        self.hits[..usize::from(self.hit_count)]
            .iter()
            .rev()
            .find(|hit| hit.tag == tag)
            .copied()
    }

    /// The box tagged `tag`, as the last frame drew it.
    pub fn by_tag(&self, tag: u16) -> Option<Hit> {
        self.lookup(tag)
    }

    /// Every box under a point, topmost first: the frame's own answer to what a finger can
    /// reach there. Untagged backdrops stay in the walk so a modal layer can stop it.
    pub fn path(&self, x: i32, y: i32) -> impl Iterator<Item = Hit> + '_ {
        Path {
            layout: self,
            x,
            y,
            after: None,
        }
    }

    /// Every tagged node's tag and rectangle, in declaration order.
    pub fn tags(&self) -> impl Iterator<Item = (u16, Rect)> + '_ {
        self.hits[..usize::from(self.hit_count)]
            .iter()
            .filter(|hit| hit.tag != 0)
            .map(|hit| (hit.tag, hit.rect))
    }

    /// The control a panel point lands on: the highest box that contains it and is not clipped
    /// away there, ties going to the later declaration. A high box with no tag is a backdrop:
    /// it answers nothing and keeps every lower box out of reach.
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.top(x, y).filter(|hit| hit.tag != 0)
    }

    /// Whether a backdrop covers this point. It answers no tag, so the scroll region beneath
    /// must not claim the press either.
    pub fn blocked(&self, x: i32, y: i32) -> bool {
        self.top(x, y)
            .is_some_and(|hit| hit.tag == 0 && hit.z_index > 0)
    }

    fn top(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits[..usize::from(self.hit_count)]
            .iter()
            .enumerate()
            .filter(|(_, hit)| hit.rect.contains(x, y) && self.through(hit, x, y))
            .max_by_key(|(index, hit)| (hit.z_index, *index))
            .map(|(_, hit)| *hit)
    }

    /// Whether a hit's box is still inside the region that clips it.
    fn through(&self, hit: &Hit, x: i32, y: i32) -> bool {
        hit.clip == 0
            || self
                .scrolls
                .get(usize::from(hit.clip) - 1)
                .is_some_and(|slot| slot.rect.contains(x, y))
    }

    /// The tag a panel point lands on.
    pub fn at(&self, x: i32, y: i32) -> Option<u16> {
        self.hit(x, y).map(|hit| hit.tag)
    }

    /// Whether a sideways drag at `x`, `y` belongs to the control under it.
    pub fn slides(&self, x: i32, y: i32) -> bool {
        self.hit(x, y).is_some_and(|hit| hit.slide)
    }

    /// The scroll region a panel point lands in, as the index intents name it by.
    pub fn area_at(&self, x: i32, y: i32) -> Option<u8> {
        self.scrolls
            .iter()
            .position(|area| !area.id.is_none() && area.rect.contains(x, y))
            .and_then(|index| u8::try_from(index).ok())
    }

    /// The last layout of the scroll box named `area`.
    pub fn scroll(&self, area: ScrollId) -> Option<ScrollInfo> {
        if area.is_none() {
            return None;
        }
        self.scrolls.iter().find(|slot| slot.id == area).copied()
    }
}

impl Tree {
    /// Writes the geometry into a caller-owned layout, so the paint path does not return a
    /// kilobyte-sized value through the stack.
    pub(crate) fn geometry_into(&self, layout: &mut Layout) {
        *layout = Layout::EMPTY;
        for index in 0..usize::from(self.len) {
            let info = self.info(NodeId(index as u16));
            if (info.style.tag != 0 || info.style.z_index > 0)
                && !info.style.is_disabled()
                && let Some(cell) = layout.hits.get_mut(usize::from(layout.hit_count))
            {
                *cell = Hit {
                    tag: info.style.tag,
                    slide: info.style.slides(),
                    z_index: info.style.z_index,
                    rect: info.rect,
                    interaction: info.style.interaction,
                    clip: if info.clipped {
                        self.clip_of(info.clip)
                    } else {
                        0
                    },
                };
                layout.hit_count += 1;
            }
        }
        for (index, slot) in self.scrolls.iter().enumerate() {
            if slot.node == NONE {
                continue;
            }
            layout.scrolls[index] = ScrollInfo {
                id: slot.id,
                rect: self.rect(NodeId(slot.node)),
                offset: slot.offset,
                content: slot.content,
                viewport: slot.viewport,
            };
        }
    }

    /// The scroll region whose box is `clip`, as a one-based slot number; zero when none.
    fn clip_of(&self, clip: Rect) -> u8 {
        self.scrolls
            .iter()
            .position(|slot| slot.node != NONE && self.rect(NodeId(slot.node)) == clip)
            .and_then(|index| u8::try_from(index + 1).ok())
            .unwrap_or(0)
    }
}

/// A walk down the boxes under one point, ordered by the frame's own stacking key.
struct Path<'a> {
    layout: &'a Layout,
    x: i32,
    y: i32,
    after: Option<(u8, usize)>,
}

impl Iterator for Path<'_> {
    type Item = Hit;

    fn next(&mut self) -> Option<Self::Item> {
        let hits = &self.layout.hits[..usize::from(self.layout.hit_count)];
        let mut best: Option<(u8, usize)> = None;
        for (index, hit) in hits.iter().enumerate() {
            if !hit.rect.contains(self.x, self.y) || !self.layout.through(hit, self.x, self.y) {
                continue;
            }
            let key = (hit.z_index, index);
            if self.after.is_some_and(|after| key >= after) {
                continue;
            }
            if best.is_none_or(|best| key > best) {
                best = Some(key);
            }
        }
        let (_, index) = best?;
        self.after = best;
        Some(hits[index])
    }
}
