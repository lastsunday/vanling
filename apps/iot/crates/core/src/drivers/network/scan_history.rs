use super::access::{AccessPoint, ApList};
use super::credentials::SavedNetworks;
use super::policy::MAX_LISTED_APS;

/// How much stronger a row has to read than the one above it before the list lets it past.
pub const LIST_HYSTERESIS_DB: i8 = 4;

/// How many rounds in a row a row may go unseen before the list drops it.
pub const LIST_MISSED_ROUNDS: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Listed {
    ap: AccessPoint,
    missed: u8,
}

impl Listed {
    const EMPTY: Self = Self {
        ap: AccessPoint::EMPTY,
        missed: 0,
    };
}

/// The list the page shows, carried from one scan round to the next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ScanHistory {
    entries: [Listed; MAX_LISTED_APS],
    len: u8,
    fresh: bool,
    published: ApList,
}

impl Default for ScanHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanHistory {
    pub const fn new() -> Self {
        Self {
            entries: [Listed::EMPTY; MAX_LISTED_APS],
            len: 0,
            fresh: true,
            published: ApList::empty(),
        }
    }

    /// Forget every row, so the next round reads the room from scratch.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Fold one round in and answer the list the page should now show.
    pub fn observe(
        &mut self,
        round: &[AccessPoint],
        saved: Option<&SavedNetworks>,
    ) -> Option<ApList> {
        let known = self.len as usize;
        for row in &mut self.entries[..known] {
            row.missed = row.missed.saturating_add(1);
        }
        for ap in round {
            match self.entries[..self.len as usize]
                .iter_mut()
                .find(|row| row.ap.bssid == ap.bssid)
            {
                Some(row) => {
                    row.ap = *ap;
                    row.missed = 0;
                }
                None if usize::from(self.len) < MAX_LISTED_APS => {
                    self.entries[usize::from(self.len)] = Listed { ap: *ap, missed: 0 };
                    self.len += 1;
                }
                None => {
                    let weakest = self.weakest();
                    if beats(ap.rssi, self.entries[weakest].ap.rssi) {
                        self.entries[weakest] = Listed { ap: *ap, missed: 0 };
                    }
                }
            }
        }
        let mut kept = 0usize;
        for index in 0..usize::from(self.len) {
            let row = self.entries[index];
            if row.missed <= LIST_MISSED_ROUNDS {
                self.entries[kept] = row;
                kept += 1;
            }
        }
        self.len = kept as u8;
        self.settle();

        let mut list = ApList::empty();
        list.len = self.len;
        for (slot, row) in list.entries[..kept].iter_mut().zip(&self.entries[..kept]) {
            *slot = row.ap;
        }
        list.mark_saved(saved.map_or(0, |saved| saved.mask(&list)));
        if !self.fresh && drawn_the_same(&list, &self.published) {
            return None;
        }
        self.fresh = false;
        self.published = list;
        Some(list)
    }

    /// The list the page is showing, marked again against the store as it now is.
    pub fn marked(&mut self, saved: Option<&SavedNetworks>) -> Option<ApList> {
        let mut list = self.published;
        list.mark_saved(saved.map_or(0, |saved| saved.mask(&list)));
        if list.saved == self.published.saved {
            return None;
        }
        self.published = list;
        Some(list)
    }

    fn settle(&mut self) {
        for index in 1..usize::from(self.len) {
            let mut at = index;
            while at > 0 && beats(self.entries[at].ap.rssi, self.entries[at - 1].ap.rssi) {
                self.entries.swap(at, at - 1);
                at -= 1;
            }
        }
    }

    fn weakest(&self) -> usize {
        let mut at = 0;
        for index in 1..usize::from(self.len) {
            let row = self.entries[index];
            let held = self.entries[at];
            let row_is_worse = row.missed > held.missed
                || (row.missed == held.missed && row.ap.rssi < held.ap.rssi);
            if row_is_worse {
                at = index;
            }
        }
        at
    }
}

fn beats(reading: i8, above: i8) -> bool {
    i16::from(reading) - i16::from(above) >= i16::from(LIST_HYSTERESIS_DB)
}

fn drawn_the_same(left: &ApList, right: &ApList) -> bool {
    left.len() == right.len()
        && left.saved == right.saved
        && left.iter().zip(right.iter()).all(|(left, right)| {
            left.bssid == right.bssid
                && left.ssid == right.ssid
                && left.secured == right.secured
                && left.bars() == right.bars()
        })
}
