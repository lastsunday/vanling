//! Shape 3 (`remote-semantic`, `/ws/semantic`): versioned semantic snapshots plus explicit
//! focus and IME control messages. The device keeps state, Layout and hit authority.

use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::remote::Generations;
use iot_core::ui::{Rect, SemanticRole, SemanticTree};

use super::wire::{FlowWindow, Submitted};

/// Magic and version prefix of an encoded semantic snapshot payload.
pub const SNAPSHOT_MAGIC: &[u8; 4] = b"VSM1";
pub const MAX_TEXT_BYTES: usize = 512;

pub use super::wire::{InputEvent, PointerInput, PointerPhase, SemanticError};

/// Encodes a semantic tree together with the screen generations it was projected at.
pub fn encode_snapshot(tree: &SemanticTree, generations: Generations) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + tree.nodes.len() * 32);
    out.extend_from_slice(SNAPSHOT_MAGIC);
    for value in [
        tree.version,
        tree.width,
        tree.height,
        tree.focus,
        u16::try_from(tree.nodes.len()).unwrap_or(u16::MAX),
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.push(generations.screen_id);
    out.extend_from_slice(&generations.topology_gen.to_le_bytes());
    out.extend_from_slice(&generations.viewport_gen.to_le_bytes());
    out.extend_from_slice(&generations.layout_gen.to_le_bytes());
    out.extend_from_slice(&generations.state_epoch.to_le_bytes());
    for node in &tree.nodes {
        out.extend_from_slice(&node.key.to_le_bytes());
        out.extend_from_slice(&node.parent.unwrap_or(u64::MAX).to_le_bytes());
        for value in [node.rect.x, node.rect.y, node.rect.w, node.rect.h] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.push(match node.role {
            SemanticRole::Group => 0,
            SemanticRole::Text => 1,
            SemanticRole::Control => 2,
            SemanticRole::Custom => 3,
        });
        out.extend_from_slice(&node.tag.to_le_bytes());
        let flags = u8::from(node.focusable)
            | (u8::from(node.disabled) << 1)
            | (u8::from(node.focused) << 2);
        out.push(flags);
        let len = node.text.len().min(MAX_TEXT_BYTES);
        out.extend_from_slice(&(len as u16).to_le_bytes());
        out.extend_from_slice(&node.text[..len]);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedSnapshot {
    pub version: u16,
    pub width: u16,
    pub height: u16,
    pub focus: u16,
    pub generations: Generations,
    pub nodes: Vec<DecodedNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedNode {
    pub key: u64,
    pub parent: Option<u64>,
    pub rect: Rect,
    pub role: u8,
    pub tag: u16,
    pub flags: u8,
    pub text: Vec<u8>,
}

pub fn decode_snapshot(bytes: &[u8]) -> Option<DecodedSnapshot> {
    let mut at = 0usize;
    let take = |at: &mut usize, len: usize| -> Option<&[u8]> {
        let end = at.checked_add(len)?;
        let slice = bytes.get(*at..end)?;
        *at = end;
        Some(slice)
    };
    let u16_at = |at: &mut usize| -> Option<u16> {
        let b = take(at, 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: &mut usize| -> Option<u32> {
        let b = take(at, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let i32_at = |at: &mut usize| -> Option<i32> { Some(u32_at(at)? as i32) };
    let u64_at = |at: &mut usize| -> Option<u64> {
        let b = take(at, 8)?;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    };
    if take(&mut at, 4)? != SNAPSHOT_MAGIC {
        return None;
    }
    let version = u16_at(&mut at)?;
    let width = u16_at(&mut at)?;
    let height = u16_at(&mut at)?;
    let focus = u16_at(&mut at)?;
    let count = usize::from(u16_at(&mut at)?);
    let screen_id = take(&mut at, 1)?[0];
    let generations = Generations::new(
        screen_id,
        u32_at(&mut at)?,
        u32_at(&mut at)?,
        u32_at(&mut at)?,
        u32_at(&mut at)?,
    );
    let mut nodes = Vec::with_capacity(count);
    for _ in 0..count {
        let key = u64_at(&mut at)?;
        let parent = match u64_at(&mut at)? {
            u64::MAX => None,
            value => Some(value),
        };
        let rect = Rect::new(
            i32_at(&mut at)?,
            i32_at(&mut at)?,
            i32_at(&mut at)?,
            i32_at(&mut at)?,
        );
        let role = take(&mut at, 1)?[0];
        if role > 3 {
            return None;
        }
        let tag = u16_at(&mut at)?;
        let flags = take(&mut at, 1)?[0];
        let len = usize::from(u16_at(&mut at)?);
        let text = take(&mut at, len)?.to_vec();
        nodes.push(DecodedNode {
            key,
            parent,
            rect,
            role,
            tag,
            flags,
            text,
        });
    }
    (at == bytes.len()).then_some(DecodedSnapshot {
        version,
        width,
        height,
        focus,
        generations,
        nodes,
    })
}

struct View {
    id: u32,
    window: FlowWindow<Arc<Vec<u8>>>,
    held: Option<u8>,
    last_input_seq: u32,
    input_seq_seen: bool,
}

struct Published {
    bytes: Arc<Vec<u8>>,
}

/// One screen's semantic control channel: shared snapshot encoding and per-view ACK windows.
pub struct SemanticScreen {
    screen_id: u8,
    generations: Generations,
    views: Vec<View>,
    published: Option<Published>,
    focus: u16,
    focus_explicit: bool,
    ime_focus: bool,
}

impl SemanticScreen {
    pub fn new(generations: Generations) -> Self {
        Self {
            screen_id: generations.screen_id,
            generations,
            views: Vec::new(),
            published: None,
            focus: 0,
            focus_explicit: false,
            ime_focus: false,
        }
    }

    pub const fn screen_id(&self) -> u8 {
        self.screen_id
    }

    pub const fn generations(&self) -> Generations {
        self.generations
    }

    pub const fn focus(&self) -> u16 {
        self.focus
    }

    /// The focus a browser explicitly requested, when one has; local page focus otherwise.
    pub const fn explicit_focus(&self) -> Option<u16> {
        if self.focus_explicit {
            Some(self.focus)
        } else {
            None
        }
    }

    pub const fn ime_focus(&self) -> bool {
        self.ime_focus
    }

    pub fn add_view(&mut self, id: u32) -> bool {
        if self.views.iter().any(|view| view.id == id) {
            return false;
        }
        self.views.push(View {
            id,
            window: FlowWindow::new(),
            held: None,
            last_input_seq: 0,
            input_seq_seen: false,
        });
        true
    }

    pub fn remove_view(&mut self, id: u32) -> bool {
        let before = self.views.len();
        self.views.retain(|view| view.id != id);
        self.views.len() != before
    }

    pub fn views(&self) -> usize {
        self.views.len()
    }

    pub fn has_demand(&self) -> bool {
        !self.views.is_empty()
    }

    pub fn inflight(&self, view: u32) -> Option<u16> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .and_then(|candidate| candidate.window.inflight())
    }

    /// The contact id a view currently holds down, for preemption tests and arbitration.
    pub fn held(&self, view: u32) -> Option<u8> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .and_then(|candidate| candidate.held)
    }

    /// Publishes a snapshotted tree when it changed or when the generations moved. Every view
    /// receives the encoded bytes through its own latest-wins window. A generation change
    /// cancels held pointers first and forces a new baseline snapshot.
    pub fn publish(
        &mut self,
        tree: &SemanticTree,
        generations: Generations,
    ) -> Vec<(u32, u16, Arc<Vec<u8>>)> {
        if generations.viewport_gen != self.generations.viewport_gen
            || generations.layout_gen != self.generations.layout_gen
            || generations.topology_gen != self.generations.topology_gen
        {
            self.cancel_held();
        }
        self.generations = generations;
        let bytes = Arc::new(encode_snapshot(tree, generations));
        if self
            .published
            .as_ref()
            .is_some_and(|last| last.bytes == bytes)
        {
            return Vec::new();
        }
        self.published = Some(Published {
            bytes: Arc::clone(&bytes),
        });
        let mut outgoing = Vec::new();
        for view in &mut self.views {
            if let Submitted::Send { seq, frame } = view.window.submit(Arc::clone(&bytes)) {
                outgoing.push((view.id, seq, frame));
            }
        }
        outgoing
    }

    /// Re-sends the latest snapshot as a baseline to one newly attached view.
    pub fn baseline_for(&mut self, view: u32) -> Option<(u16, Arc<Vec<u8>>)> {
        let published = self.published.as_ref()?;
        let view = self
            .views
            .iter_mut()
            .find(|candidate| candidate.id == view)?;
        match view.window.submit(Arc::clone(&published.bytes)) {
            Submitted::Send { seq, frame } => Some((seq, frame)),
            Submitted::Queued => None,
        }
    }

    pub fn ack(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<Vec<u8>>)> {
        self.views
            .iter_mut()
            .find(|candidate| candidate.id == view)?
            .window
            .ack(seq)
    }

    pub fn timeout(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<Vec<u8>>)> {
        self.views
            .iter_mut()
            .find(|candidate| candidate.id == view)?
            .window
            .timeout(seq)
    }

    fn cancel_held(&mut self) {
        for view in &mut self.views {
            view.held = None;
        }
    }

    fn valid(&self, generations: &Generations) -> Result<(), SemanticError> {
        if generations.screen_id != self.screen_id
            || generations.topology_gen != self.generations.topology_gen
            || generations.viewport_gen != self.generations.viewport_gen
            || generations.layout_gen != self.generations.layout_gen
            || generations.state_epoch != self.generations.state_epoch
        {
            return Err(SemanticError::Stale);
        }
        Ok(())
    }

    /// Validates a pointer message against the screen generations and tracks held contacts per
    /// view. A generation mismatch is dropped as stale, cancelling the held contact.
    pub fn pointer(
        &mut self,
        view: u32,
        generations: Generations,
        input: PointerInput,
    ) -> Result<InputEvent, SemanticError> {
        self.valid(&generations)?;
        let view = self
            .views
            .iter_mut()
            .find(|candidate| candidate.id == view)
            .ok_or(SemanticError::Detached)?;
        if view.input_seq_seen && input.seq <= view.last_input_seq {
            return Err(SemanticError::Stale);
        }
        view.input_seq_seen = true;
        view.last_input_seq = input.seq;
        match input.phase {
            PointerPhase::Down | PointerPhase::Move => view.held = Some(input.id),
            PointerPhase::Up | PointerPhase::Cancel => {
                if view.held == Some(input.id) {
                    view.held = None;
                }
            }
        }
        Ok(InputEvent::Pointer(input))
    }

    /// Explicit focus request from the browser; the device accepts only current generations.
    pub fn set_focus(
        &mut self,
        generations: Generations,
        tag: u16,
    ) -> Result<InputEvent, SemanticError> {
        self.valid(&generations)?;
        self.focus = tag;
        self.focus_explicit = true;
        self.ime_focus = tag != 0;
        Ok(InputEvent::Focus {
            tag,
            focused: tag != 0,
        })
    }

    /// IME composition/commit bytes for the focused control, rejected when stale or unfocused.
    pub fn ime(
        &mut self,
        generations: Generations,
        bytes: &[u8],
    ) -> Result<InputEvent, SemanticError> {
        self.valid(&generations)?;
        if !self.ime_focus {
            return Err(SemanticError::BadRequest);
        }
        if bytes.len() > MAX_TEXT_BYTES {
            return Err(SemanticError::BadRequest);
        }
        Ok(InputEvent::Ime {
            bytes: bytes.to_vec(),
        })
    }

    /// Releases one view's held contact, e.g. when the shared controller lease moves away.
    pub fn release_held(&mut self, view: u32) -> Option<InputEvent> {
        self.views
            .iter_mut()
            .find(|candidate| candidate.id == view)
            .and_then(|candidate| candidate.held.take())
            .map(|id| InputEvent::Cancelled { id })
    }

    /// Releases every held contact when a view detaches or the screen is removed.
    pub fn detach(&mut self, view: u32) -> Vec<InputEvent> {
        let cancelled = self.release_held(view);
        self.remove_view(view);
        cancelled.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::{BoxConstraints, PaintScreen, Style, Ui};

    fn tree(focus_tag: u16, label: &[u8]) -> SemanticTree {
        let mut ui = Ui::headless(200, 120, PaintScreen::default());
        ui.column(Style::new().width(200).height(120), |ui| {
            ui.text(label, Style::new().width(120).height(16).nowrap());
            ui.custom(
                Style::new().width(40).height(24).tag(focus_tag).focusable(),
                |_, _, _| {},
            );
        });
        ui.layout(BoxConstraints::tight(
            200 * iot_core::ui::PX,
            120 * iot_core::ui::PX,
        ));
        ui.focus(focus_tag);
        ui.project_semantic()
    }

    fn gens(viewport: u32, layout: u32, epoch: u32) -> Generations {
        Generations::new(0, 1, viewport, layout, epoch)
    }

    #[test]
    fn a_snapshot_round_trips_geometry_text_and_generations() {
        let tree = tree(7, b"lamp");
        let generations = gens(2, 3, 4);
        let bytes = encode_snapshot(&tree, generations);
        let decoded = decode_snapshot(&bytes).expect("decodes");
        assert_eq!(decoded.version, iot_core::ui::SEMANTIC_VERSION);
        assert_eq!(
            (decoded.width, decoded.height, decoded.focus),
            (200, 120, 7)
        );
        assert_eq!(decoded.generations, generations);
        assert_eq!(decoded.nodes.len(), tree.nodes.len());
        assert!(decoded.nodes.iter().any(|node| node.text == b"lamp"));
        assert!(
            decoded
                .nodes
                .iter()
                .any(|node| node.tag == 7 && node.flags & 4 != 0)
        );
        assert_eq!(decode_snapshot(&bytes[..bytes.len() - 1]), None);
        assert_eq!(decode_snapshot(b"VSM1"), None);
    }

    #[test]
    fn publish_shares_one_encoding_and_baseline_serves_new_views() {
        let generations = gens(1, 1, 1);
        let mut screen = SemanticScreen::new(generations);
        assert!(screen.add_view(1));
        assert!(screen.add_view(2));
        let out = screen.publish(&tree(0, b"a"), generations);
        assert_eq!(out.len(), 2);
        assert!(Arc::ptr_eq(&out[0].2, &out[1].2), "encoded once");
        assert!(
            screen.publish(&tree(0, b"a"), generations).is_empty(),
            "unchanged"
        );
        let changed = screen.publish(&tree(0, b"b"), gens(1, 1, 2));
        assert!(
            changed.is_empty(),
            "views still await first ACK; frame queues latest-wins"
        );
        assert_eq!(screen.ack(1, out[0].1).map(|next| next.0), Some(2));
        // A late view gets the latest snapshot as baseline without a new encode.
        assert!(screen.add_view(3));
        let baseline = screen.baseline_for(3).expect("baseline send");
        let decoded = decode_snapshot(&baseline.1).expect("decodes");
        assert_eq!(decoded.generations.state_epoch, 2);
        assert!(decoded.nodes.iter().any(|node| node.text == b"b"));
    }

    #[test]
    fn stale_generations_focus_and_ime_are_rejected_and_resize_cancels_held_contact() {
        let generations = gens(1, 1, 1);
        let mut screen = SemanticScreen::new(generations);
        assert!(screen.add_view(1));
        let down = PointerInput {
            id: 3,
            seq: 1,
            x: 10,
            y: 12,
            phase: PointerPhase::Down,
        };
        assert_eq!(
            screen.pointer(1, generations, down),
            Ok(InputEvent::Pointer(down))
        );
        assert_eq!(
            screen.pointer(1, gens(1, 1, 0), down),
            Err(SemanticError::Stale),
            "old epoch is refused"
        );
        assert_eq!(screen.held(1), Some(3));
        let resize = gens(2, 2, 1);
        let _ = screen.publish(&tree(0, b"a"), resize);
        assert_eq!(
            screen.held(1),
            None,
            "generation change cancels the held contact"
        );
        assert_eq!(screen.pointer(1, resize, down), Err(SemanticError::Stale));
        let moved = PointerInput {
            id: 3,
            seq: 2,
            x: 20,
            y: 22,
            phase: PointerPhase::Move,
        };
        assert_eq!(
            screen.pointer(1, resize, moved),
            Ok(InputEvent::Pointer(moved))
        );
        assert_eq!(screen.held(1), Some(3));
        assert_eq!(
            screen.set_focus(resize, 9),
            Ok(InputEvent::Focus {
                tag: 9,
                focused: true
            })
        );
        assert!(screen.ime_focus());
        assert_eq!(
            screen.ime(resize, b"hi"),
            Ok(InputEvent::Ime {
                bytes: b"hi".to_vec()
            })
        );
        assert_eq!(screen.ime(gens(2, 2, 9), b"hi"), Err(SemanticError::Stale));
        assert_eq!(
            screen.set_focus(resize, 0),
            Ok(InputEvent::Focus {
                tag: 0,
                focused: false
            })
        );
        assert_eq!(screen.ime(resize, b"hi"), Err(SemanticError::BadRequest));
    }

    #[test]
    fn detach_cancels_a_held_pointer_and_removes_the_view() {
        let generations = gens(1, 1, 1);
        let mut screen = SemanticScreen::new(generations);
        assert!(screen.add_view(4));
        let down = PointerInput {
            id: 9,
            seq: 2,
            x: 1,
            y: 2,
            phase: PointerPhase::Down,
        };
        let _ = screen.pointer(4, generations, down);
        assert_eq!(
            screen.detach(4),
            alloc::vec![InputEvent::Cancelled { id: 9 }]
        );
        assert_eq!(screen.views(), 0);
        assert_eq!(
            screen.pointer(4, generations, down),
            Err(SemanticError::Detached)
        );
    }
}
