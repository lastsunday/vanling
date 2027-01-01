//! The panel's own controls, replayed by a bench build that has no finger.

mod point;
mod script;
mod slot;

pub(crate) use self::slot::Slot;

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::Wiring;
use crate::run_with;
use crate::services::network::shape;
use crate::services::network::shape::Band;
use crate::services::network::shape::LIST_ROWS;
use crate::services::network::shape::{DialogChoice, Shape};
use crate::shared::intent::Confirm;
use crate::shared::intent::Key;
use crate::shared::intent::{Intent, recognize};
use crate::shared::model::NetworkView;
use crate::state::{DeviceManager, DeviceState, PageId, env};
use iot_core::demand::ClockSink;
use iot_core::drivers::board::{
    HasAudio, HasCamera, HasDiagnostics, HasInput, HasMotion, HasPlayback, HasRecording, HasStorage,
};
use iot_core::drivers::input::{FINGER_LONG_PRESS, GestureEvent, InputEvent, SwipeDirection};
use iot_core::drivers::network::{ApList, LinkPhase, Ssid};

use crate::runtime::feature::input::IntentBus;

use self::point::{
    Touch, answer_point, band_center, cancel_point, hold_point, row_point, strip_point,
};

/// The panel replay's entry: the product frame loop with [`Slot`] registered.
pub async fn run<B, C>(board: B, wiring: Wiring<C>) -> !
where
    B: HasInput
        + HasMotion
        + HasAudio
        + HasPlayback
        + HasCamera
        + HasRecording
        + HasStorage
        + HasDiagnostics,
    C: ClockSink,
{
    let bus = &wiring.runtime.bus;
    run_with(board, wiring, Some(Box::new(Slot::new(bus)))).await
}

const BAND_X: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    TapRowUnderLink,
    AskToLeave,
    KeepTheLink,
    LeaveAsk,
    LeaveGo,
    ReopenTheRowJustLeft,
    RejoinTheRowJustLeft,
    DropTheKeyboard,
    AskToForget,
    Forget,
    Rescan,
    Done,
}

const ACT_PASSES: u16 = 120;

pub struct PanelBench {
    touches: Option<Vec<Touch>>,
    next: usize,
    answered: bool,
    typed: Option<usize>,
    missing_reported: bool,
    absent_reported: bool,
    typed_parts_read: bool,
    joining_read: bool,
    draftless_read: bool,
    rejoined: bool,
    act: Act,
    sent: bool,
    picked: Option<(bool, bool)>,
    passes: u16,
}

impl PanelBench {
    pub const fn new() -> Self {
        Self {
            touches: None,
            next: 0,
            answered: false,
            typed: None,
            missing_reported: false,
            absent_reported: false,
            typed_parts_read: false,
            joining_read: false,
            draftless_read: false,
            rejoined: false,
            act: Act::TapRowUnderLink,
            sent: false,
            picked: None,
            passes: 0,
        }
    }

    pub fn step(&mut self, manager: &DeviceManager, bus: &IntentBus) {
        let state = manager.state_ref();
        let view = manager.services().snapshot(state.page()).network;
        self.read_parts(state, &view);
        if self.touches.is_none() {
            let Some((ssid, psk)) = ssid().zip(psk()) else {
                if state.page() == PageId::Network && state.network.aps.is_some() {
                    self.absent("this build was named no network and no passphrase to replay");
                }
                return;
            };
            let Some(plan) = self.plan(state, &view, ssid, psk) else {
                return;
            };
            self.touches = Some(plan);
        }
        let plan = self.touches.as_ref().expect("built just above");
        if let Some(touch) = plan.get(self.next) {
            if self.next + 1 == plan.len() {
                self.typed = Some(view.entry.map_or(0, |entry| entry.len()));
            }
            self.publish(bus, *touch);
            self.next += 1;
            return;
        }
        if self.answered {
            self.walk(manager, bus);
            return;
        }
        match state.network.link.phase {
            LinkPhase::Connected => {
                let typed = self.typed.unwrap_or(0);
                let wanted = psk().map_or(0, |psk| psk.len());
                self.answered = true;
                if typed == wanted {
                    log::info!(
                        "[BENCH] the panel's own credential is on the air: {typed} characters typed, \
                         {} taps, and the radio has an address",
                        plan.len()
                    );
                } else {
                    log::error!(
                        "[BENCH] the radio is up, but the draft was {typed} characters of {wanted} \
                         when OK was pressed: the radio accepted something the keyboard did not type"
                    );
                }
            }
            LinkPhase::Failed(kind) => {
                self.answered = true;
                log::error!(
                    "[BENCH] the radio refused what the panel typed: {kind:?} after {} taps",
                    plan.len()
                );
            }
            LinkPhase::Off | LinkPhase::Scanning | LinkPhase::Connecting => {}
        }
    }

    fn read_parts(&mut self, state: &DeviceState, view: &NetworkView) {
        if state.page() != PageId::Network {
            return;
        }
        let showing = |part: Band| part.showing(*view, state.network.link);
        if view.keyboard && view.entry.is_none() && !self.draftless_read {
            self.draftless_read = true;
            log::error!(
                "[BENCH] the keyboard is up with no draft under it: the keys are drawn from the \
                 draft and the strip is hidden with them, so the page has nothing to put below its \
                 header and no control left on it"
            );
        }
        if view.keyboard && !self.typed_parts_read {
            self.typed_parts_read = true;
            if showing(Band::Content) && !showing(Band::Controls) && !showing(Band::Overlay) {
                log::info!("[BENCH] a finger is typing, and the strip is not drawn with the keys");
            } else {
                log::error!(
                    "[BENCH] the page under the keyboard is drawn wrong: content {}, strip {}, \
                     box {}",
                    showing(Band::Content),
                    showing(Band::Controls),
                    showing(Band::Overlay),
                );
            }
        }
        if state.network.link.phase == LinkPhase::Connecting && !self.joining_read {
            self.joining_read = true;
            if showing(Band::Overlay) && !showing(Band::Content) && showing(Band::Controls) {
                log::info!(
                    "[BENCH] an attempt is in flight: the box is over the list and the strip is \
                     still offered"
                );
            } else {
                log::error!(
                    "[BENCH] the radio is joining and the page is not saying so: box {}, list \
                     hidden {}, strip {}",
                    showing(Band::Overlay),
                    !showing(Band::Content),
                    showing(Band::Controls),
                );
            }
        }
    }

    fn plan(
        &mut self,
        state: &DeviceState,
        view: &NetworkView,
        ssid: &str,
        psk: &str,
    ) -> Option<Vec<Touch>> {
        if state.page() != PageId::Network || view.keyboard {
            return None;
        }
        let list = state.network.aps?;
        let wanted = Ssid::from_octets(ssid.as_bytes());
        let Some(index) = list.iter().position(|ap| ap.ssid == wanted) else {
            if !list.is_empty() && !self.missing_reported {
                self.missing_reported = true;
                log::warn!(
                    "[BENCH] the network this build was named is not among the {} listed yet; \
                     a later round may carry it",
                    list.len()
                );
            }
            return None;
        };
        if !list.get(index).is_some_and(|ap| ap.secured) {
            log::error!(
                "[BENCH] the network this build was named asks for no passphrase, so the panel path \
                 this bench exists for is not being exercised"
            );
            self.answered = true;
            return None;
        }
        let script = script::script_for(psk.as_bytes())?;
        let mut touches = Vec::with_capacity(script.len() + 2);
        let slides = index
            .saturating_sub(LIST_ROWS - 1)
            .min(list.len().saturating_sub(LIST_ROWS));
        let band = index - slides;
        for _ in 0..slides {
            touches.push(Touch::NextPage);
        }
        touches.push(Touch::At {
            x: BAND_X,
            y: band_center(band),
            at_ms: 0,
        });
        for tap in &script {
            let rect = Shape::PANEL
                .key_box(tap.cell)
                .expect("a script only taps cells the grid has");
            touches.push(Touch::At {
                x: (rect.x + rect.w / 2) as u16,
                y: (rect.y + rect.h / 2) as u16,
                at_ms: tap.at_ms,
            });
        }
        let ok = Shape::PANEL
            .key_box(shape::cell_of(Key::Connect).expect("the grid has connect"))
            .expect("a cell of the grid");
        touches.push(Touch::At {
            x: (ok.x + ok.w / 2) as u16,
            y: (ok.y + ok.h / 2) as u16,
            at_ms: script.last().map_or(0, |tap| tap.at_ms) + 100,
        });
        log::info!(
            "[BENCH] replaying a credential through the panel: {index} is band {band} after \
             {slides} slides, {} taps in all",
            touches.len()
        );
        Some(touches)
    }

    fn walk(&mut self, manager: &DeviceManager, bus: &IntentBus) {
        let state = manager.state_ref();
        let view = manager.services().snapshot(state.page()).network;
        self.passes = self.passes.saturating_add(1);
        match self.act {
            Act::TapRowUnderLink => {
                if !self.sent {
                    if !state.network.link.is_leavable() {
                        return self.unwalkable(state, "no link is up");
                    }
                    log::info!("[BENCH] tapping band 0 under the link, which must pick nothing");
                    self.picked = Some(a_pick_showing(&view));
                    return self.send(bus, row_point(0));
                }
                if self.picked != Some(a_pick_showing(&view)) {
                    log::error!(
                        "[BENCH] the row under the link took a pick: a link to leave is not a row \
                         to pick"
                    );
                    self.act = Act::Done;
                    return;
                }
                log::info!("[BENCH] the row under the link took no pick, and no keyboard came up");
                self.advance(Act::AskToLeave);
            }
            Act::AskToLeave => {
                if !self.sent {
                    if !state.network.link.is_leavable() {
                        return self.unwalkable(state, "no link is up");
                    }
                    log::info!("[BENCH] tapping the strip, which asks to leave the link it is on");
                    return self.send(bus, strip_point());
                }
                if view.confirm == Some(Confirm::Leave) {
                    log::info!("[BENCH] the strip asked about leaving, and nothing is down yet");
                    return self.advance(Act::KeepTheLink);
                }
                self.stop_if_stale(format_args!(
                    "the strip was tapped with a link up and asked nothing"
                ));
            }
            Act::KeepTheLink => {
                if !self.sent {
                    return self.send(bus, answer_point(DialogChoice::Keep));
                }
                if view.confirm.is_none() {
                    if state.network.link.is_leavable() {
                        log::info!("[BENCH] KEEP left the question undone and the link up");
                    } else {
                        log::error!(
                            "[BENCH] KEEP took the link down, which is what the action is for"
                        );
                    }
                    return self.advance(Act::LeaveAsk);
                }
                self.stop_if_stale(format_args!(
                    "the box's own KEEP did not take the question away, which leaves it saying {:?}",
                    view.confirm,
                ));
            }
            Act::LeaveAsk => {
                if !self.sent {
                    return self.send(bus, strip_point());
                }
                if view.confirm == Some(Confirm::Leave) {
                    log::info!("[BENCH] the strip asked again; the action's own answer is next");
                    return self.advance(Act::LeaveGo);
                }
                self.stop_if_stale(format_args!(
                    "the strip was tapped again with a link up and asked nothing"
                ));
            }
            Act::LeaveGo => {
                if !self.sent {
                    return self.send(bus, answer_point(DialogChoice::Act));
                }
                if !state.network.link.is_leavable() && state.network.link.address.is_none() {
                    log::info!("[BENCH] the link is down and the page is back on the list");
                    return self.advance(if self.rejoined {
                        Act::AskToForget
                    } else {
                        Act::RejoinTheRowJustLeft
                    });
                }
                self.stop_if_stale(format_args!(
                    "the action's own tap did not take the link down (it says {:?} with the \
                     address {:?})",
                    state.network.link.phase, state.network.link.address,
                ));
            }
            Act::RejoinTheRowJustLeft => {
                let Some(band) = picked_band(state, &view) else {
                    return self
                        .unwalkable(state, "the row the link was on is not on a band showing");
                };
                if !self.sent {
                    log::info!(
                        "[BENCH] tapping band {band}, the row the link was just taken off and this \
                         device has the passphrase for"
                    );
                    return self.send(bus, row_point(band));
                }
                if state.network.link.is_leavable() {
                    if view.keyboard || view.entry.is_some() {
                        log::error!(
                            "[BENCH] a row this device has the passphrase for opened the keyboard: \
                             the copy on the part is what such a row is joined with, and asking for \
                             one is asking the user to type a secret the device already has"
                        );
                        self.act = Act::Done;
                        return;
                    }
                    if saved_band(state, &view).is_none() {
                        log::error!(
                            "[BENCH] the row that brought the link back is not one this device has \
                             saved, so the copy it joined with came from nowhere"
                        );
                        self.act = Act::Done;
                        return;
                    }
                    log::info!(
                        "[BENCH] the saved row brought the link back up with the copy on the part, \
                         and the page asked for nothing"
                    );
                    self.rejoined = true;
                    return self.advance(Act::AskToLeave);
                }
                self.stop_if_stale(format_args!(
                    "tapping the saved row did not bring the link up (it says {:?} with the address \
                     {:?})",
                    state.network.link.phase, state.network.link.address,
                ));
            }
            Act::ReopenTheRowJustLeft => {
                let Some(band) = picked_band(state, &view) else {
                    return self
                        .unwalkable(state, "the row the link was on is not on a band showing");
                };
                if !self.sent {
                    log::info!("[BENCH] tapping band {band}, the row the link was just taken off");
                    return self.send(bus, row_point(band));
                }
                match view.entry {
                    None if view.keyboard => {
                        log::error!(
                            "[BENCH] the row the link was left from opened the keyboard over no \
                             draft: the page drew nothing below its header"
                        );
                        self.act = Act::Done;
                    }
                    None => self.stop_if_stale(format_args!(
                        "tapping the row the link was left from opened nothing"
                    )),
                    Some(entry) => {
                        log::info!(
                            "[BENCH] the row the link was left from opens a fresh entry: the \
                             keyboard is up over {} characters, and the draft the link dropped is \
                             not back",
                            entry.len(),
                        );
                        self.advance(Act::DropTheKeyboard);
                    }
                }
            }
            Act::DropTheKeyboard => {
                if !self.sent {
                    return self.send(bus, cancel_point());
                }
                if !view.keyboard && view.selected.is_none() {
                    log::info!("[BENCH] the entry's own cancel puts the page back on the list");
                    return self.advance(Act::Rescan);
                }
                self.stop_if_stale(format_args!(
                    "the keyboard's cancel left the entry where it was: keyboard up {}, row \
                     picked {}",
                    view.keyboard,
                    view.selected.is_some(),
                ));
            }
            Act::AskToForget => {
                let Some(band) = saved_band(state, &view) else {
                    return self.unwalkable(state, "no saved row is on one of the bands showing");
                };
                if !self.sent {
                    log::info!("[BENCH] holding band {band}, which asks to forget that network");
                    return self.send(bus, hold_point(band));
                }
                if let Some(Confirm::Forget(ap)) = view.confirm {
                    log::info!(
                        "[BENCH] the hold asked to forget {:?}",
                        ap.ssid.as_display_text().unwrap_or("<unprintable>"),
                    );
                    return self.advance(Act::Forget);
                }
                self.stop_if_stale(format_args!(
                    "the hold asked nothing, which leaves the question {:?}",
                    view.confirm,
                ));
            }
            Act::Forget => {
                if !self.sent {
                    return self.send(bus, answer_point(DialogChoice::Act));
                }
                if saved_band(state, &view).is_none() && view.confirm.is_none() {
                    log::info!("[BENCH] the saved mark is gone from the row the finger held");
                    return self.advance(Act::ReopenTheRowJustLeft);
                }
                self.stop_if_stale(format_args!(
                    "the action's own tap left the row the finger held marked ({:#010b} over {} \
                     rows) with the question {:?}",
                    marks(state),
                    state.network.aps.map_or(0, |list| list.len()),
                    view.confirm,
                ));
            }
            Act::Rescan => {
                if !self.sent {
                    log::info!("[BENCH] tapping the strip with no link, which asks to look around");
                    return self.send(bus, strip_point());
                }
                if !view.rescan_wait {
                    log::info!("[BENCH] the strip's own round came back");
                    return self.advance(Act::Done);
                }
                self.stop_if_stale(format_args!(
                    "the strip asked to look around and no round came back"
                ));
            }
            Act::Done => {}
        }
    }

    fn unwalkable(&mut self, state: &DeviceState, why: &str) {
        log::error!(
            "[BENCH] the page's own controls cannot be walked: {why} (phase {:?})",
            state.network.link.phase
        );
        self.act = Act::Done;
    }

    fn send(&mut self, bus: &IntentBus, touch: Touch) {
        self.sent = true;
        self.passes = 0;
        self.publish(bus, touch);
    }

    fn advance(&mut self, act: Act) {
        self.act = act;
        self.sent = false;
        self.passes = 0;
    }

    fn stop_if_stale(&mut self, why: core::fmt::Arguments<'_>) {
        if self.passes < ACT_PASSES {
            return;
        }
        log::error!("[BENCH] {why} in {ACT_PASSES} passes; the walk stops here");
        self.act = Act::Done;
    }

    fn absent(&mut self, why: &str) {
        if self.absent_reported {
            return;
        }
        self.absent_reported = true;
        log::error!("[BENCH] {why}");
    }

    fn publish(&self, bus: &IntentBus, touch: Touch) {
        let event = match touch {
            Touch::At { x, y, at_ms } => InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 40,
                at_ms,
            }),
            Touch::Hold { x, y } => InputEvent::Gesture(GestureEvent::LongPress {
                id: 0,
                x,
                y,
                held_ms: u16::from(FINGER_LONG_PRESS) + 100,
            }),
            Touch::NextPage => InputEvent::Gesture(GestureEvent::Swipe {
                id: 0,
                direction: SwipeDirection::Up,
                x: BAND_X + 10,
                y: band_center(LIST_ROWS - 1),
                end_x: BAND_X + 10,
                end_y: 0,
                held_ms: 40,
                distance_px: band_center(LIST_ROWS - 1),
                at_ms: 0,
            }),
        };
        let _ = bus.try_send(Intent::Input(recognize(event, 0)));
    }
}

fn a_pick_showing(view: &NetworkView) -> (bool, bool) {
    (view.keyboard, view.selected.is_some())
}

fn band_where(
    state: &DeviceState,
    view: &NetworkView,
    matches: impl Fn(&ApList, usize) -> bool,
) -> Option<usize> {
    let list = state.network.aps?;
    let top = usize::from(view.list_top);
    (top..top + LIST_ROWS)
        .find(|index| matches(&list, *index))
        .map(|index| index - top)
}

fn saved_band(state: &DeviceState, view: &NetworkView) -> Option<usize> {
    band_where(state, view, |list, index| list.is_saved(index))
}

fn marks(state: &DeviceState) -> u8 {
    let Some(list) = state.network.aps else {
        return 0;
    };
    (0..list.len()).fold(0, |marks, index| {
        marks | u8::from(list.is_saved(index)) << index
    })
}

fn picked_band(state: &DeviceState, view: &NetworkView) -> Option<usize> {
    let picked = view.selected?;
    band_where(state, view, |list, index| {
        list.get(index)
            .is_some_and(|ap| ap.is_same_network(&picked))
    })
}

impl Default for PanelBench {
    fn default() -> Self {
        Self::new()
    }
}

fn credentials() -> Option<(&'static str, &'static str)> {
    env::build_wifi_credentials()
}

fn ssid() -> Option<&'static str> {
    credentials().map(|(ssid, _)| ssid)
}

fn psk() -> Option<&'static str> {
    credentials().map(|(_, psk)| psk)
}

#[cfg(test)]
mod tests;
