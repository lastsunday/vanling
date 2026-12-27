//! The screens the device can present and the generations that date what each one shows.

use super::panel::{FOOTER_ROWS, PANEL_COLUMNS, PANEL_ROWS};

/// Most screens one device topology may carry: the panel plus virtual surfaces.
pub const MAX_SCREENS: usize = 4;

pub type ScreenId = u8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenKind {
    #[default]
    Physical,
    Virtual,
}

/// The screen's rectangle in the device topology, in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
}

impl ScreenRect {
    pub const fn new(x: i16, y: i16, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }
}

/// One first-class screen: identity, kind, placement and the generation of its last changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    id: ScreenId,
    kind: ScreenKind,
    rect: ScreenRect,
    width: u16,
    height: u16,
    rotation: u16,
    scale_pct: u16,
    viewport_gen: u32,
    layout_gen: u32,
    active: bool,
}

impl Screen {
    pub const fn physical(id: ScreenId, width: u16, height: u16) -> Self {
        Self {
            id,
            kind: ScreenKind::Physical,
            rect: ScreenRect::new(0, 0, width, height),
            width,
            height,
            rotation: 0,
            scale_pct: 100,
            viewport_gen: 1,
            layout_gen: 1,
            active: true,
        }
    }

    pub const fn virtual_screen(id: ScreenId, rect: ScreenRect) -> Self {
        Self {
            id,
            kind: ScreenKind::Virtual,
            rect,
            width: rect.w,
            height: rect.h,
            rotation: 0,
            scale_pct: 100,
            viewport_gen: 1,
            layout_gen: 1,
            active: true,
        }
    }

    pub const fn id(self) -> ScreenId {
        self.id
    }

    pub const fn kind(self) -> ScreenKind {
        self.kind
    }

    pub const fn rect(self) -> ScreenRect {
        self.rect
    }

    pub const fn width(self) -> u16 {
        self.width
    }

    pub const fn height(self) -> u16 {
        self.height
    }

    pub const fn rotation(self) -> u16 {
        self.rotation
    }

    pub const fn scale_pct(self) -> u16 {
        self.scale_pct
    }

    pub const fn viewport_gen(self) -> u32 {
        self.viewport_gen
    }

    pub const fn layout_gen(self) -> u32 {
        self.layout_gen
    }

    pub const fn active(self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    pub fn bump_viewport(&mut self) -> u32 {
        self.viewport_gen = self.viewport_gen.wrapping_add(1);
        self.viewport_gen
    }

    pub fn bump_layout(&mut self) -> u32 {
        self.layout_gen = self.layout_gen.wrapping_add(1);
        self.layout_gen
    }
}

/// What one screen needs to paint and project a frame at its current generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub screen_id: ScreenId,
    pub topology_gen: u32,
    pub viewport_gen: u32,
    pub layout_gen: u32,
    pub state_epoch: u32,
    pub width: u16,
    pub height: u16,
    pub rotation: u16,
    pub scale_pct: u16,
    pub footer_rows: u16,
}

impl Presentation {
    pub const fn physical(width: u16, height: u16) -> Self {
        Self {
            screen_id: 0,
            topology_gen: 1,
            viewport_gen: 1,
            layout_gen: 1,
            state_epoch: 1,
            width,
            height,
            rotation: 0,
            scale_pct: 100,
            footer_rows: FOOTER_ROWS as u16,
        }
    }

    /// Width and height are already the page's content size; no footer is subtracted twice.
    pub const fn content(width: u16, height: u16) -> Self {
        Self {
            footer_rows: 0,
            ..Self::physical(width, height)
        }
    }

    pub const fn content_height(self) -> usize {
        (self.height as usize).saturating_sub(self.footer_rows as usize)
    }

    pub const fn viewport(self) -> Viewport {
        Viewport {
            width: self.width as usize,
            height: self.content_height(),
            footer_rows: self.footer_rows as usize,
        }
    }
}

/// The dynamic dimensions a page reads instead of panel-wide constants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Viewport {
    /// Display width in pixels.
    pub width: usize,
    /// Page content height in pixels (display height minus the footer band).
    pub height: usize,
    /// Rows the always-on footer keeps at the bottom.
    pub footer_rows: usize,
}

impl Viewport {
    pub const fn new(width: usize, height: usize, footer_rows: usize) -> Self {
        Self {
            width,
            height,
            footer_rows,
        }
    }

    pub const fn display_height(self) -> usize {
        self.height.saturating_add(self.footer_rows)
    }
}

/// The device's screen list and the generations that bound every projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topology {
    screens: [Option<Screen>; MAX_SCREENS],
    topology_gen: u32,
    state_epoch: u32,
}

impl Topology {
    pub const fn new() -> Self {
        let mut screens = [None; MAX_SCREENS];
        screens[0] = Some(Screen::physical(0, PANEL_COLUMNS as u16, PANEL_ROWS as u16));
        Self {
            screens,
            topology_gen: 1,
            state_epoch: 1,
        }
    }

    pub const fn with_physical(width: u16, height: u16) -> Self {
        let mut screens = [None; MAX_SCREENS];
        screens[0] = Some(Screen::physical(0, width, height));
        Self {
            screens,
            topology_gen: 1,
            state_epoch: 1,
        }
    }

    pub const fn topology_gen(&self) -> u32 {
        self.topology_gen
    }

    pub const fn state_epoch(&self) -> u32 {
        self.state_epoch
    }

    pub fn screens(&self) -> impl Iterator<Item = &Screen> + '_ {
        self.screens.iter().flatten()
    }

    pub fn screen(&self, id: ScreenId) -> Option<&Screen> {
        self.screens
            .iter()
            .flatten()
            .find(|screen| screen.id() == id)
    }

    fn slot_mut(&mut self, id: ScreenId) -> Option<&mut Screen> {
        self.screens
            .iter_mut()
            .flatten()
            .find(|screen| screen.id() == id)
    }

    fn free_id(&self) -> Option<ScreenId> {
        (1..=u8::MAX).find(|id| self.screen(*id).is_none())
    }

    pub fn add_virtual(&mut self, width: u16, height: u16, rect: ScreenRect) -> Option<ScreenId> {
        if width == 0 || height == 0 {
            return None;
        }
        let id = self.free_id()?;
        let slot = self.screens.iter_mut().find(|slot| slot.is_none())?;
        *slot = Some(Screen::virtual_screen(
            id,
            ScreenRect::new(
                rect.x,
                rect.y,
                if rect.w == 0 { width } else { rect.w },
                if rect.h == 0 { height } else { rect.h },
            ),
        ));
        let screen = slot.as_mut()?;
        screen.width = width;
        screen.height = height;
        self.topology_gen = self.topology_gen.wrapping_add(1);
        Some(id)
    }

    /// Removes a virtual screen; the physical product panel stays.
    pub fn remove(&mut self, id: ScreenId) -> bool {
        let Some(slot) = self
            .screens
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|screen| screen.id() == id))
        else {
            return false;
        };
        if slot.is_some_and(|screen| screen.kind() == ScreenKind::Physical) {
            return false;
        }
        *slot = None;
        self.topology_gen = self.topology_gen.wrapping_add(1);
        true
    }

    pub fn set_rect(&mut self, id: ScreenId, rect: ScreenRect) -> bool {
        let Some(screen) = self.slot_mut(id) else {
            return false;
        };
        if screen.rect == rect {
            return true;
        }
        screen.rect = rect;
        if screen.kind == ScreenKind::Virtual && (rect.w != screen.width || rect.h != screen.height)
        {
            screen.width = rect.w;
            screen.height = rect.h;
            screen.bump_viewport();
            screen.bump_layout();
        }
        self.topology_gen = self.topology_gen.wrapping_add(1);
        true
    }

    /// Resizes a virtual screen. Physical screens reject size changes from the remote side.
    pub fn resize_virtual(&mut self, id: ScreenId, width: u16, height: u16) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        let Some(screen) = self.slot_mut(id) else {
            return false;
        };
        if screen.kind != ScreenKind::Virtual || (screen.width == width && screen.height == height)
        {
            return false;
        }
        screen.width = width;
        screen.height = height;
        screen.rect.w = width;
        screen.rect.h = height;
        screen.bump_viewport();
        screen.bump_layout();
        self.topology_gen = self.topology_gen.wrapping_add(1);
        true
    }

    /// Marks page state changed so every screen's projection advances its epoch.
    pub fn touch_state(&mut self) -> u32 {
        self.state_epoch = self.state_epoch.wrapping_add(1);
        self.state_epoch
    }

    /// Marks every screen's layout rebuilt, for a change shared by all screens in v1.
    pub fn touch_layouts(&mut self) {
        for screen in self.screens.iter_mut().flatten() {
            screen.bump_layout();
        }
    }

    /// Marks a screen's layout changed without changing its pixel dimensions.
    pub fn touch_layout(&mut self, id: ScreenId) -> bool {
        let Some(screen) = self.slot_mut(id) else {
            return false;
        };
        screen.bump_layout();
        true
    }

    pub fn presentation(&self, id: ScreenId) -> Option<Presentation> {
        let screen = self.screen(id)?;
        Some(Presentation {
            screen_id: id,
            topology_gen: self.topology_gen,
            viewport_gen: screen.viewport_gen,
            layout_gen: screen.layout_gen,
            state_epoch: self.state_epoch,
            width: screen.width,
            height: screen.height,
            rotation: screen.rotation,
            scale_pct: screen.scale_pct,
            footer_rows: FOOTER_ROWS as u16,
        })
    }
}

impl Default for Topology {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_topology_is_one_physical_panel() {
        let topology = Topology::default();
        assert_eq!(topology.screens().count(), 1);
        let presentation = topology.presentation(0).expect("physical screen");
        assert_eq!((presentation.width, presentation.height), (320, 240));
        assert_eq!(presentation.footer_rows, FOOTER_ROWS as u16);
        assert_eq!(presentation.content_height(), 228);
        assert_eq!(presentation.viewport().height, 228);
        assert_eq!(topology.topology_gen(), 1);
        assert_eq!(topology.state_epoch(), 1);
    }

    #[test]
    fn virtual_screens_add_move_and_remove_without_fixed_aspect() {
        let mut topology = Topology::new();
        let id = topology
            .add_virtual(800, 300, ScreenRect::new(320, 0, 800, 300))
            .expect("virtual screen");
        assert_eq!(topology.topology_gen(), 2);
        let screen = topology.screen(id).expect("added");
        assert_eq!(screen.kind(), ScreenKind::Virtual);
        assert_eq!((screen.width(), screen.height()), (800, 300));
        assert_eq!(topology.screens().count(), 2);

        assert!(topology.resize_virtual(id, 640, 480));
        let presentation = topology.presentation(id).expect("still there");
        assert_eq!((presentation.width, presentation.height), (640, 480));
        assert_eq!(presentation.viewport_gen, 2);
        assert_eq!(presentation.layout_gen, 2);
        assert_eq!(topology.topology_gen(), 3);

        assert!(topology.remove(id));
        assert!(topology.screen(id).is_none());
        assert_eq!(topology.topology_gen(), 4);
        assert!(!topology.remove(0), "the physical panel stays");
    }

    #[test]
    fn physical_resize_is_rejected_and_generations_advance_only_on_change() {
        let mut topology = Topology::new();
        assert!(!topology.resize_virtual(0, 640, 480));
        assert_eq!(topology.screen(0).map(|screen| screen.width()), Some(320));

        let before = topology.presentation(0).expect("physical");
        assert_eq!(topology.touch_state(), 2);
        assert!(topology.touch_layout(0));
        let after = topology.presentation(0).expect("physical");
        assert_eq!(after.state_epoch, 2);
        assert_eq!(after.layout_gen, before.layout_gen + 1);
        assert_eq!(after.viewport_gen, before.viewport_gen);
        assert_eq!(after.topology_gen, before.topology_gen);
    }

    #[test]
    fn virtual_rect_change_resizes_and_bumps_topology() {
        let mut topology = Topology::new();
        let id = topology
            .add_virtual(400, 300, ScreenRect::new(0, 0, 400, 300))
            .expect("room");
        assert!(topology.set_rect(id, ScreenRect::new(10, 20, 500, 250)));
        let presentation = topology.presentation(id).expect("there");
        assert_eq!((presentation.width, presentation.height), (500, 250));
        assert_eq!(presentation.viewport_gen, 2);
        assert_eq!(topology.screen(id).expect("there").rect().x, 10);
    }
}
