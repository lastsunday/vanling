//! The scroll bar's three states: never shown, shown while the box moves, always shown.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollBarMode {
    Off,
    #[default]
    Auto,
    On,
}

impl ScrollBarMode {
    /// The segment index a picker draws this mode at.
    pub const fn index(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Auto => 1,
            Self::On => 2,
        }
    }
}
