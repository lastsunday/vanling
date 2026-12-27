//! The panel's one clipboard: RAM only, so a copied value never reaches flash or a log.

use crate::shared::intent::CLIP_BYTES;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Clipboard {
    bytes: [u8; CLIP_BYTES],
    len: u16,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            bytes: [0; CLIP_BYTES],
            len: 0,
        }
    }
}

impl Clipboard {
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len()]
    }

    /// Replaces the clipboard; a longer value keeps its head, which is what the panel can hold.
    pub fn set(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(CLIP_BYTES);
        self.bytes[..len].copy_from_slice(&bytes[..len]);
        self.len = len as u16;
    }
}

impl core::fmt::Debug for Clipboard {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Clipboard")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_kept_whole_and_a_longer_one_keeps_its_head() {
        let mut clipboard = Clipboard::default();
        assert!(clipboard.is_empty());
        clipboard.set(b"hello");
        assert_eq!(clipboard.as_bytes(), b"hello");
        clipboard.set(&[b'x'; CLIP_BYTES + 4]);
        assert_eq!(clipboard.len(), CLIP_BYTES);
        assert_eq!(clipboard.as_bytes(), &[b'x'; CLIP_BYTES]);
    }

    #[test]
    fn the_debug_print_names_no_text() {
        let mut clipboard = Clipboard::default();
        clipboard.set(b"secret");
        let shown = alloc::format!("{clipboard:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("len"), "{shown}");
    }
}
