//! The network worker's side: what the panel asks for, the page it is showing, and the scan
//! list. The command vocabulary belongs to `crate::state::NetworkCommand`. This is the one file
//! under `workers` that names the radio's types.

use core::cell::Cell;
use core::future::Future;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use crate::state::{NetworkCommand, PageId};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use iot_core::drivers::network::{ApList, Ipv4, SavedNetworks};

use crate::shared::model::SntpServer;

use super::http::Http;
use super::inbox::{Inbox, Retained};

/// How many commands may wait: one frame's largest burst, so the normal path is lossless. An
/// entry gives way only when the worker is more than a frame behind.
pub(crate) const COMMAND_SLOTS: usize = 8;

pub type NetworkInbox = Inbox<NetworkCommand, COMMAND_SLOTS>;

/// The coordinator's handle on the network worker, owned by [`crate::runtime::Runtime`] so the
/// channels live in one place.
pub struct Network {
    /// Coordinator → worker: what the panel asked the link to do.
    pub commands: NetworkInbox,
    /// Coordinator → worker: the page the panel is showing, as a retained value.
    pub page: PageWatch,
    /// Worker → coordinator: the newest scan list, and which round produced it.
    pub scan: Scan,
    /// Worker → coordinator: the gateway DHCP handed out, kept after the link drops.
    pub gateway: Retained<Option<Ipv4>>,
    /// The HTTP requests the same task runs on this stack.
    pub http: Http,
    /// The SNTP server and manual trigger, shared with the SNTP task even when the link loops
    /// are parked or setting up.
    pub sntp: SntpControl,
}

impl Network {
    pub(crate) const fn new() -> Self {
        Self {
            commands: NetworkInbox::new(),
            page: PageWatch::new(),
            scan: Scan::new(),
            gateway: Retained::new(),
            http: Http::new(),
            sntp: SntpControl::new(SntpServer::DEFAULT),
        }
    }
}

/// The SNTP task's live configuration and one-shot manual wake. A config change updates the
/// shared server and wakes the task; a manual request sets the one-slot flag and wakes the same
/// task, so both apply without waiting for a link command loop.
pub struct SntpControl {
    server: Mutex<CriticalSectionRawMutex, Cell<SntpServer>>,
    manual: AtomicBool,
    wake: Signal<CriticalSectionRawMutex, ()>,
}

impl SntpControl {
    const fn new(server: SntpServer) -> Self {
        Self {
            server: Mutex::new(Cell::new(server)),
            manual: AtomicBool::new(false),
            wake: Signal::new(),
        }
    }

    pub fn server(&self) -> SntpServer {
        self.server.lock(|slot| slot.get())
    }

    pub fn set_server(&self, server: SntpServer) {
        let changed = self.server.lock(|slot| slot.replace(server) != server);
        if changed {
            self.wake.signal(());
        }
    }

    pub fn request_sync(&self) {
        self.manual.store(true, Ordering::Release);
        self.wake.signal(());
    }

    pub fn take_manual(&self) -> bool {
        self.manual.swap(false, Ordering::AcqRel)
    }

    pub async fn wait_wake(&self) {
        self.wake.wait().await;
    }
}

/// The scan worker's published snapshot: the newest list, plus a counter that advances once per
/// completed round even when the list did not change. The page reads the counter from `/rescan`
/// and polls until it moves — a list alone cannot say whether the round it asked for has run.
pub struct Scan {
    list: Retained<ApList>,
    generation: AtomicU32,
}

impl Scan {
    pub(crate) const fn new() -> Self {
        Self {
            list: Retained::new(),
            generation: AtomicU32::new(0),
        }
    }

    pub fn take(&self) -> Option<ApList> {
        self.list.take()
    }

    pub fn peek(&self) -> Option<ApList> {
        self.list.peek()
    }

    pub fn ready(&self) -> impl Future<Output = ()> {
        self.list.ready()
    }

    pub fn publish(&self, list: &ApList) {
        self.list.publish(list);
    }

    /// Re-marks the list the page is already showing against the store, without waiting for the
    /// next scan round: a tap seconds later must join with the copy the part now holds rather than
    /// ask for a passphrase again. A list that is not up says nothing to re-mark.
    pub fn remark(&self, saved: Option<&SavedNetworks>) {
        let Some(mut list) = self.list.peek() else {
            return;
        };
        list.mark_saved(saved.map_or(0, |networks| networks.mask(&list)));
        self.publish(&list);
    }

    /// One successful scan round finished, whether or not its list differed from the last. The
    /// release pairs with [`Self::generation`], so a reader that sees round N reads a list from N
    /// or later.
    pub fn complete(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Acquire)
    }
}

/// The panel's page, for the network worker, which cannot reach device state: a retained value it
/// reads rather than a message it receives. The end of the splash reaches it as a command like
/// everything else the panel asks for.
pub struct PageWatch {
    pub(crate) page: AtomicU8,
    pub(crate) changed: Signal<CriticalSectionRawMutex, ()>,
}

impl PageWatch {
    pub(crate) const fn new() -> Self {
        Self {
            page: AtomicU8::new(PageId::Input.code()),
            changed: Signal::new(),
        }
    }

    pub fn publish(&self, page: PageId) {
        if self.page.swap(page.code(), Ordering::Relaxed) != page.code() {
            self.changed.signal(());
        }
    }

    pub fn shows(&self, page: PageId) -> bool {
        self.page.load(Ordering::Relaxed) == page.code()
    }

    /// Resolves after the panel moves to another page.
    pub async fn wait_change(&self) {
        self.changed.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::drivers::network::{AccessPoint, Credentials, Ssid};

    fn round_list(saved: bool) -> ApList {
        let mut list = ApList::from_ranked(&[AccessPoint {
            ssid: Ssid::from_octets(b"target"),
            bssid: [7; 6],
            channel: 11,
            rssi: -50,
            secured: true,
        }]);
        list.mark_saved(u8::from(saved));
        list
    }

    #[test]
    fn a_round_advances_the_generation_even_when_the_list_is_the_same() {
        let scan = Scan::new();
        assert_eq!(scan.generation(), 0, "nothing has been scanned yet");

        scan.publish(&round_list(false));
        assert_eq!(
            scan.generation(),
            0,
            "publishing a list is not the end of a round"
        );

        scan.complete();
        scan.complete();
        assert_eq!(
            scan.generation(),
            2,
            "each finished round is a new generation, changed list or not"
        );
        assert_eq!(
            scan.peek().map(|list| list.len()),
            Some(1),
            "the list the page reads is still the published one"
        );
        assert!(
            scan.take().is_some(),
            "the panel takes the list once, as before"
        );
    }

    #[test]
    fn a_save_marks_the_list_the_page_is_already_showing() {
        let scan = Scan::new();
        scan.publish(&round_list(false));
        let mut store = SavedNetworks::empty();
        store.remember(&Credentials::from_text("target", "ab").expect("a credential"));

        scan.remark(Some(&store));
        assert!(
            scan.peek().expect("the list is still there").is_saved(0),
            "the row the panel just saved is marked on the list it is already drawing, without \
             waiting for the next scan round"
        );

        scan.remark(None);
        assert!(
            !scan.peek().expect("the list is still there").is_saved(0),
            "and a store that no longer holds it takes the mark back"
        );
    }
}
