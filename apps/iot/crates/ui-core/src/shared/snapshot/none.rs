//! The page-less snapshot: no page publishes anything, so the frame carries an empty unit.

use crate::shared::route::PageId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageSnapshot;

impl PageSnapshot {
    /// No page layer means no page motion to advance.
    pub fn animating(&self, _page: PageId) -> bool {
        false
    }
}
