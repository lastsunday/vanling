//! What one gesture means on the Network page, and what each control it offers does.

#[cfg(test)]
mod tests;

use crate::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use crate::drivers::network::{AccessPoint, LinkPhase, LinkStatus, NetworkMode, SetupHost};
use crate::shared::intent::Confirm;
use crate::shared::intent::{BusinessIntent, InputIntent, NavigationIntent, NetworkIntent};
use crate::shared::model::{DeviceState, NetworkView};
use crate::shared::pages::network::shape;
use crate::shared::pages::network::shape::{Band, Shape, ToolbarCell};
use crate::shared::route::PageId;

pub fn bind(
    op: &InputIntent,
    current: &DeviceState,
    draft: NetworkView,
    shape: Shape,
) -> Option<BusinessIntent> {
    match op.event {
        InputEvent::Gesture(GestureEvent::Tap { x, y, at_ms, .. }) => {
            tap(current, draft, shape, x, y, at_ms)
        }
        InputEvent::Gesture(GestureEvent::LongPress { x, y, .. }) => {
            hold(current, draft, shape, x, y)
        }
        InputEvent::Gesture(GestureEvent::Swipe { direction, .. }) if !draft.keyboard => {
            if draft.confirm.is_some() {
                return Some(BusinessIntent::Network(NetworkIntent::Dismiss));
            }
            if !Band::Content.showing(draft, current.network.link) {
                return None;
            }
            match direction {
                SwipeDirection::Up => {
                    Some(BusinessIntent::Network(NetworkIntent::Scroll { rows: 1 }))
                }
                SwipeDirection::Down => {
                    Some(BusinessIntent::Network(NetworkIntent::Scroll { rows: -1 }))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn tap(
    current: &DeviceState,
    draft: NetworkView,
    shape: Shape,
    x: u16,
    y: u16,
    at_ms: u32,
) -> Option<BusinessIntent> {
    if draft.keyboard {
        let entry = draft.entry?;
        return shape
            .key_at(entry.layer(), x, y)
            .map(|key| BusinessIntent::Network(NetworkIntent::Key { key, at_ms }));
    }
    if let Some(answer) = answer_at(current, draft, shape, x, y) {
        return Some(answer);
    }
    if let Some(cell) = shape.toolbar_cell_at(x, y) {
        return strip(draft, current.network.link).command(cell);
    }
    if !Band::Content.showing(draft, current.network.link) {
        return None;
    }
    let band = shape.list_band_at(y)?;
    ap_at(current, draft, band).map(|ap| BusinessIntent::Network(NetworkIntent::Choose(ap)))
}

fn hold(
    current: &DeviceState,
    draft: NetworkView,
    shape: Shape,
    x: u16,
    y: u16,
) -> Option<BusinessIntent> {
    if draft.keyboard {
        return None;
    }
    if let Some(answer) = answer_at(current, draft, shape, x, y) {
        return Some(answer);
    }
    if !Band::Content.showing(draft, current.network.link) {
        return None;
    }
    let band = shape.list_band_at(y)?;
    ap_at(current, draft, band).map(|ap| BusinessIntent::Network(NetworkIntent::AskForget(ap)))
}

fn answer_at(
    current: &DeviceState,
    draft: NetworkView,
    shape: Shape,
    x: u16,
    y: u16,
) -> Option<BusinessIntent> {
    if current.network.link.shows_setup_box() {
        let answers = answers(current.network.link);
        return match shape.dialog_choice_at(x, y) {
            Some(shape::DialogChoice::Keep) => Some(answers.keep.command),
            Some(shape::DialogChoice::Act) => Some(answers.act.command),
            None => None,
        };
    }
    let confirm: Confirm = draft.confirm?;
    Some(match shape.dialog_choice_at(x, y) {
        Some(shape::DialogChoice::Act) => BusinessIntent::Network(NetworkIntent::Answer(confirm)),
        Some(shape::DialogChoice::Keep) | None => BusinessIntent::Network(NetworkIntent::Dismiss),
    })
}

fn ap_at(current: &DeviceState, draft: NetworkView, band: usize) -> Option<AccessPoint> {
    let index = usize::from(draft.list_top) + band;
    current.network.aps.and_then(|list| list.get(index))
}

/// What a box does, which is also what the view has to call it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Cancel,
    Scan,
    Wait,
    Leave,
    Test,
    Forget,
    Keep,
    AccessPoint,
    Panel,
    Pass,
    NoPass,
}

/// One box: the outcome it asks for and the command a tap sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control {
    pub kind: ControlKind,
    pub command: BusinessIntent,
}

/// The action strip: one box, or two while setup mode has two verbs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strip {
    pub left: Option<Control>,
    pub right: Control,
}

impl Strip {
    /// The command a tap on `cell` sends; a waiting cell names none, so a tap on it does
    /// nothing rather than resignalling the ask it is waiting for.
    pub fn command(self, cell: ToolbarCell) -> Option<BusinessIntent> {
        let control = match (cell, self.left) {
            (ToolbarCell::Left, Some(left)) => left,
            _ => self.right,
        };
        (control.kind != ControlKind::Wait).then_some(control.command)
    }

    /// What `cell` does.
    pub fn kind(self, cell: ToolbarCell) -> ControlKind {
        match (cell, self.left) {
            (ToolbarCell::Left, Some(left)) => left.kind,
            _ => self.right.kind,
        }
    }

    /// Whether the strip is split, which is also whether the left box is drawn.
    pub fn is_split(self) -> bool {
        self.left.is_some()
    }
}

/// The strip the page is offering right now.
pub fn strip(draft: NetworkView, link: LinkStatus) -> Strip {
    let asked = draft.join_wait || draft.setup_wait.is_some();
    if let NetworkMode::Setup { host, cancellable } = link.mode {
        let right = Control {
            kind: if asked {
                ControlKind::Wait
            } else {
                match host {
                    SetupHost::Panel => ControlKind::AccessPoint,
                    SetupHost::AccessPoint => ControlKind::Panel,
                }
            },
            command: BusinessIntent::Network(NetworkIntent::SwitchHost),
        };
        let left = match (host, cancellable) {
            (_, true) => Some(Control {
                kind: if draft.setup_wait.is_some() {
                    ControlKind::Wait
                } else {
                    ControlKind::Cancel
                },
                command: BusinessIntent::Network(NetworkIntent::CloseSetup),
            }),
            (SetupHost::Panel, false) => Some(Control {
                kind: if draft.busy() {
                    ControlKind::Wait
                } else {
                    ControlKind::Scan
                },
                command: BusinessIntent::Network(NetworkIntent::ScanNow),
            }),
            (SetupHost::AccessPoint, false) => None,
        };
        return Strip { left, right };
    }
    if link.mode.is_browsing() {
        let left = Control {
            kind: if draft.busy() {
                ControlKind::Wait
            } else {
                ControlKind::Scan
            },
            command: BusinessIntent::Network(NetworkIntent::ScanNow),
        };
        let right = Control {
            kind: if asked {
                ControlKind::Wait
            } else {
                ControlKind::AccessPoint
            },
            command: BusinessIntent::Network(NetworkIntent::SwitchHost),
        };
        return Strip {
            left: Some(left),
            right,
        };
    }
    if link.is_leavable() {
        let left = Control {
            kind: ControlKind::Leave,
            command: BusinessIntent::Network(NetworkIntent::Leave),
        };
        // A test page needs an address to reach; until the link has one, the cell waits.
        let reachable = link.phase == LinkPhase::Connected && link.address.is_some();
        let right = Control {
            kind: if reachable {
                ControlKind::Test
            } else {
                ControlKind::Wait
            },
            command: BusinessIntent::Navigation(NavigationIntent::Go(PageId::Http.code())),
        };
        return Strip {
            left: Some(left),
            right,
        };
    }
    Strip {
        left: None,
        right: Control {
            kind: if draft.busy() {
                ControlKind::Wait
            } else {
                ControlKind::Scan
            },
            command: BusinessIntent::Network(NetworkIntent::ScanNow),
        },
    }
}

/// The setup box's two answers: what each does, and what each asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answers {
    pub keep: Control,
    pub act: Control,
}

/// The answers to the box a phone's setup is read in.
pub fn answers(link: LinkStatus) -> Answers {
    let keep = if link.setup_password.is_some() {
        Control {
            kind: ControlKind::NoPass,
            command: BusinessIntent::Network(NetworkIntent::SetOpenAccessPoint(true)),
        }
    } else {
        Control {
            kind: ControlKind::Pass,
            command: BusinessIntent::Network(NetworkIntent::SetOpenAccessPoint(false)),
        }
    };
    Answers {
        keep,
        act: Control {
            kind: ControlKind::Panel,
            command: BusinessIntent::Network(NetworkIntent::SwitchHost),
        },
    }
}

/// What a confirmation's action button does: the thing itself, not the button it is.
pub fn confirm_verb(confirm: Confirm) -> ControlKind {
    match confirm {
        Confirm::Leave => ControlKind::Leave,
        Confirm::Forget(_) => ControlKind::Forget,
    }
}
