//! Where the device is: the route table plus a fixed-depth stack. A page is a destination, not a
//! picture — a board with no panel still lands on one. A transient is pushed over the shown page
//! and popped at the end of its lifetime; the button replaces the top (a tab, not a history).

use super::PageId;
use crate::drivers::board::Backed;
use crate::shared::model::{MAX_LIGHTS, SurfaceRole};

/// How many pages can sit over the root. Two is what the device uses today (root + splash);
/// the slack leaves room for a page that opens another without unwinding the cycle.
pub const MAX_DEPTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Navigator {
    stack: [PageId; MAX_DEPTH],
    depth: usize,
}

impl Default for Navigator {
    fn default() -> Self {
        Self::new(PageId::default())
    }
}

impl Navigator {
    /// A stack holding only `root`.
    pub const fn new(root: PageId) -> Self {
        Self {
            stack: [root; MAX_DEPTH],
            depth: 1,
        }
    }

    /// The page on screen.
    pub const fn current(&self) -> PageId {
        self.stack[self.depth - 1]
    }

    /// The page the stack was opened on. It survives every pop, so this is where the device
    /// lands when the transient above it ends.
    pub const fn root(&self) -> PageId {
        self.stack[0]
    }

    /// The pages on the stack, bottom first. The last one is [`Self::current`].
    pub fn entries(&self) -> &[PageId] {
        &self.stack[..self.depth]
    }

    /// Show `page` in place of the current one: the top-level move, with no history behind it.
    pub fn go(&mut self, page: PageId, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) {
        self.stack[self.depth - 1] = reachable(page, backed, roles);
    }

    /// Show `page` over the current one. At `MAX_DEPTH` the top is replaced instead, so a
    /// runaway push cannot grow the stack past its capacity.
    pub fn push(&mut self, page: PageId, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) {
        let page = reachable(page, backed, roles);
        if self.depth == MAX_DEPTH {
            self.stack[MAX_DEPTH - 1] = page;
            return;
        }
        self.stack[self.depth] = page;
        self.depth += 1;
    }

    /// Drop the top; the root stays. Returns the page now on screen.
    pub fn pop(&mut self) -> PageId {
        if self.depth > 1 {
            self.depth -= 1;
        }
        self.current()
    }

    /// The button: the cycle's next backed page, in place. A transient has nowhere to go until
    /// its lifetime ends, so this leaves it up.
    pub fn advance(&mut self, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) -> PageId {
        let next = self.current().next_page(backed, roles);
        self.go(next, backed, roles);
        self.current()
    }
}

/// A page the board cannot back is not somewhere the device could arrive.
fn reachable(page: PageId, backed: Backed, roles: [SurfaceRole; MAX_LIGHTS]) -> PageId {
    if page.is_available(backed, roles) {
        page
    } else {
        PageId::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::motion::MotionCapabilities;

    const ALL_BACKED: Backed = Backed {
        files: false,
        motion: Some(MotionCapabilities::EMPTY),
        audio: true,
        playback: true,
        camera: true,
        network: true,
        recording: true,
    };
    const ALL_ROLES: [SurfaceRole; MAX_LIGHTS] = [SurfaceRole::Screen, SurfaceRole::Lamp];
    const SCREEN: [SurfaceRole; MAX_LIGHTS] = [SurfaceRole::Screen, SurfaceRole::Absent];

    #[test]
    fn a_new_stack_shows_only_its_root() {
        let nav = Navigator::new(PageId::Camera);
        assert_eq!(nav.current(), PageId::Camera);
        assert_eq!(nav.root(), PageId::Camera);
        assert_eq!(nav.depth, 1);
    }

    #[test]
    fn the_default_stack_is_on_the_default_page() {
        assert_eq!(Navigator::default().current(), PageId::default());
    }

    #[test]
    fn the_entries_are_the_stack_bottom_first() {
        let mut nav = Navigator::new(PageId::Camera);
        nav.push(PageId::Splash, ALL_BACKED, ALL_ROLES);
        assert_eq!(
            nav.entries(),
            &[PageId::Camera, PageId::Splash],
            "the root is first and the page on screen last"
        );
    }

    #[test]
    fn go_replaces_the_top_without_growing_the_stack() {
        let mut nav = Navigator::new(PageId::Input);
        nav.push(PageId::Splash, ALL_BACKED, ALL_ROLES);
        nav.go(PageId::Camera, ALL_BACKED, ALL_ROLES);
        assert_eq!(nav.current(), PageId::Camera);
        assert_eq!(nav.root(), PageId::Input);
        assert_eq!(nav.depth, 2, "the page it replaced is gone");
    }

    #[test]
    fn pop_drops_the_top_and_the_root_survives() {
        let mut nav = Navigator::new(PageId::Network);
        nav.push(PageId::Splash, ALL_BACKED, ALL_ROLES);
        assert_eq!(nav.pop(), PageId::Network);
        assert_eq!(nav.pop(), PageId::Network, "the root has nowhere to go");
        assert_eq!(nav.depth, 1);
    }

    #[test]
    fn a_push_past_the_capacity_replaces_the_top() {
        let mut nav = Navigator::new(PageId::Input);
        for page in [PageId::Camera, PageId::Audio, PageId::Network] {
            nav.push(page, ALL_BACKED, ALL_ROLES);
        }
        assert_eq!(nav.depth, MAX_DEPTH);
        nav.push(PageId::Speaker, ALL_BACKED, ALL_ROLES);
        assert_eq!(
            nav.depth, MAX_DEPTH,
            "the stack cannot grow past its capacity"
        );
        assert_eq!(nav.current(), PageId::Speaker);
    }

    #[test]
    fn a_page_the_board_cannot_back_falls_back_to_the_root_page() {
        let bare = Backed::NONE;
        let mut nav = Navigator::new(PageId::Input);
        nav.go(PageId::Camera, bare, SCREEN);
        assert_eq!(nav.current(), PageId::default());
        nav.push(PageId::Audio, bare, SCREEN);
        assert_eq!(nav.current(), PageId::default());
    }

    #[test]
    fn the_cycle_steps_in_place_and_skips_what_the_board_cannot_back() {
        let bare = Backed::NONE;
        let mut nav = Navigator::new(PageId::Input);
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Env,
            "a page that needs nothing comes first"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Clock,
            "then the clock page"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::System,
            "then the system page"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Text,
            "then the other one"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Widgets,
            "then the widget bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Advanced,
            "then the advanced bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Feedback,
            "then the feedback bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Extended,
            "then the extended bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Chart,
            "then the chart bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Data,
            "then the data bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Planner,
            "then the planner bench"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Records,
            "then the records bench"
        );
        assert_eq!(nav.advance(bare, SCREEN), PageId::List, "then the feed");
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Scroll,
            "then the bar demo"
        );
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Lighting,
            "then the breath demo"
        );
        assert_eq!(nav.advance(bare, SCREEN), PageId::Menu, "then home");
        assert_eq!(
            nav.advance(bare, SCREEN),
            PageId::Input,
            "and the lap comes round"
        );
        assert_eq!(nav.depth, 1);

        let mut nav = Navigator::new(PageId::Input);
        assert_eq!(nav.advance(ALL_BACKED, ALL_ROLES), PageId::Attitude);
        assert_eq!(nav.depth, 1, "the cycle is a tab, not a history");
        assert_eq!(nav.root(), PageId::Attitude, "the top is the root");
    }

    #[test]
    fn a_lamp_board_lands_on_rgb_but_not_the_screen_lighting_page() {
        let lamp = [SurfaceRole::Lamp, SurfaceRole::Absent];
        assert!(PageId::Rgb.is_available(Backed::NONE, lamp));
        assert!(!PageId::Lighting.is_available(Backed::NONE, lamp));
        let mut nav = Navigator::new(PageId::Input);
        nav.go(PageId::Lighting, Backed::NONE, lamp);
        assert_eq!(nav.current(), PageId::default());
        nav.go(PageId::Rgb, Backed::NONE, lamp);
        assert_eq!(nav.current(), PageId::Rgb);
    }

    #[test]
    fn a_transient_stays_up_through_a_button_press() {
        let mut nav = Navigator::new(PageId::Input);
        nav.push(PageId::Splash, ALL_BACKED, ALL_ROLES);
        assert_eq!(nav.advance(ALL_BACKED, ALL_ROLES), PageId::Splash);
        assert_eq!(nav.depth, 2, "and does not disturb what it covers");
    }
}
