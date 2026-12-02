//! One finger holding one control: a press binds the finger to the tag it landed on, and only
//! that finger may slide or lift the control afterwards.

/// The finger's control, if it still holds one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grip {
    held: Option<(u8, u16)>,
}

impl Default for Grip {
    fn default() -> Self {
        Self::new()
    }
}

impl Grip {
    pub const fn new() -> Self {
        Self { held: None }
    }

    /// Binds `id` to `tag`, replacing whatever control any finger held before: the panel is one
    /// surface, and a new press is the one the user means.
    pub fn press(&mut self, id: u8, tag: u16) {
        self.held = Some((id, tag));
    }

    /// The control `id` holds, if the press was its own.
    pub fn held(&self, id: u8) -> Option<u16> {
        self.held
            .filter(|&(held, _)| held == id)
            .map(|(_, tag)| tag)
    }

    /// Whether any finger holds a control.
    pub fn any(&self) -> bool {
        self.held.is_some()
    }

    /// Drops whatever any finger held.
    pub fn clear(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_binds_only_its_own_finger() {
        let mut grip = Grip::default();
        grip.press(1, 7);
        assert_eq!(grip.held(1), Some(7));
        assert_eq!(grip.held(2), None);
        assert!(grip.any());
    }

    #[test]
    fn a_second_press_moves_the_hold() {
        let mut grip = Grip::default();
        grip.press(1, 7);
        grip.press(2, 9);
        assert_eq!(grip.held(1), None);
        assert_eq!(grip.held(2), Some(9));
    }

    #[test]
    fn a_clear_drops_whichever_finger_held() {
        let mut grip = Grip::default();
        grip.press(2, 9);
        assert_eq!(grip.held(1), None, "another finger cannot lift it");
        grip.clear();
        assert_eq!(grip.held(2), None);
        assert!(!grip.any());
    }
}
