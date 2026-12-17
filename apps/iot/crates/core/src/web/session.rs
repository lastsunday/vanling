//! The resumption secrets a TLS server hands to returning clients: a page reload or a reopened
//! lane then skips the key exchange, and the whole store is small enough to keep in RAM.

use alloc::vec::Vec;

/// Sessions kept at once. A full store overwrites its oldest slot: the client that comes back
/// matters more than the one that never does.
pub struct Sessions<const N: usize> {
    entries: [Option<(Vec<u8>, Vec<u8>)>; N],
    next: usize,
}

impl<const N: usize> Sessions<N> {
    pub const fn new() -> Self {
        Self {
            entries: [const { None }; N],
            next: 0,
        }
    }

    /// Stores `value` against `key`, replacing any earlier value for it.
    pub fn put(&mut self, key: Vec<u8>, value: Vec<u8>) {
        match self
            .entries
            .iter_mut()
            .find(|entry| entry.as_ref().is_some_and(|(id, _)| *id == key))
        {
            Some(entry) => *entry = Some((key, value)),
            None => {
                self.entries[self.next] = Some((key, value));
                self.next = (self.next + 1) % N;
            }
        }
    }

    /// The value for `key`, which stays available for another ask.
    pub fn get(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.entries
            .iter()
            .flatten()
            .find(|(id, _)| id == key)
            .map(|(_, value)| value.clone())
    }

    /// The value for `key`, removed so a resumed ticket cannot be replayed.
    pub fn take(&mut self, key: &[u8]) -> Option<Vec<u8>> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.as_ref().is_some_and(|(id, _)| id == key))?;
        entry.take().map(|(_, value)| value)
    }
}

impl<const N: usize> Default for Sessions<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_session_is_kept_for_get_and_spent_by_take() {
        let mut sessions = Sessions::<2>::new();
        sessions.put(b"id".to_vec(), b"secret".to_vec());
        assert_eq!(sessions.get(b"id"), Some(b"secret".to_vec()));
        assert_eq!(sessions.get(b"id"), Some(b"secret".to_vec()));
        assert_eq!(sessions.take(b"id"), Some(b"secret".to_vec()));
        assert_eq!(sessions.take(b"id"), None);
        assert_eq!(sessions.get(b"id"), None);
    }

    #[test]
    fn the_oldest_slot_makes_room_once_the_store_is_full() {
        let mut sessions = Sessions::<2>::new();
        sessions.put(b"one".to_vec(), b"1".to_vec());
        sessions.put(b"two".to_vec(), b"2".to_vec());
        sessions.put(b"three".to_vec(), b"3".to_vec());
        assert_eq!(sessions.get(b"one"), None);
        assert_eq!(sessions.get(b"two"), Some(b"2".to_vec()));
        assert_eq!(sessions.get(b"three"), Some(b"3".to_vec()));
    }
}
