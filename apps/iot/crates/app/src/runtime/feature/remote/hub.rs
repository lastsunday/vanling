//! Device-side remote-screen hub: one shared per-screen encoder and per-view outboxes.
//! Each form keeps its own sessions and codecs here; the transport only asks which view
//! has something to send and feeds ACKs and input back in.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use iot_core::drivers::capture;
use iot_core::drivers::capture::CapturedFrame;
use iot_core::drivers::input::remote::{RemoteButtonInput, RemoteInput};
use iot_core::drivers::input::{ButtonInfo, MAX_TOUCH_POINTS, TouchEvent, TouchPoint, TouchStatus};
use iot_core::remote::{FrameKind, Generations, ScenePixels};
use iot_core::ui::Topology;

use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};

use super::wire;
use super::wire::{ButtonInput, ButtonPhase, ErrorCode, InputError, PointerInput, PointerPhase};

use super::mirror::{self, MirrorKind, MirrorScreen};
use super::scene::{Payload, SceneChunk, SceneScreen};

/// Independent forms share framing and the hub registry, never page or session state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Mirror,
    Scene,
}

impl Form {
    pub const fn device_caps(self) -> u32 {
        match self {
            Self::Mirror => wire::CAP_RAW565 | wire::CAP_JPEG | wire::CAP_MIRROR_CONFIG,
            Self::Scene => super::scene::DEVICE_CAPS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachError {
    Unsupported,
    Capability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorConfigError {
    Unsupported,
    Capability,
}

/// One binary frame on a view's outgoing path, before its 24-byte header is attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub kind: FrameKind,
    pub seq: u16,
    pub generations: Generations,
    pub payload: Payload,
}

/// Outbox cap per view: a socket that stops draining does not grow without bound.
pub const MAX_OUTBOX: usize = 8;

struct ViewState {
    id: u32,
    form: Form,
    screen_id: u8,
    caps: u32,
    queue: VecDeque<Outgoing>,
    texts: VecDeque<String>,
    detached: bool,
    last_input_seq: u32,
    input_seq_seen: bool,
    held_pointers: [u32; 8],
    held_buttons: u64,
}

impl ViewState {
    fn pointer_held(&self, id: u8) -> bool {
        let bit = 1u32 << (id & 31);
        self.held_pointers[usize::from(id >> 5)] & bit != 0
    }

    fn set_pointer_held(&mut self, id: u8, held: bool) {
        let bit = 1u32 << (id & 31);
        let slot = &mut self.held_pointers[usize::from(id >> 5)];
        if held {
            *slot |= bit;
        } else {
            *slot &= !bit;
        }
    }

    fn button_held(&self, id: u8) -> bool {
        self.held_buttons & (1u64 << id) != 0
    }

    fn set_button_held(&mut self, id: u8, held: bool) {
        let bit = 1u64 << id;
        if held {
            self.held_buttons |= bit;
        } else {
            self.held_buttons &= !bit;
        }
    }

    fn clear_held(&mut self) {
        self.held_pointers = [0; 8];
        self.held_buttons = 0;
    }
}

pub struct Hub {
    topology: Topology,
    next_view: u32,
    views: Vec<ViewState>,
    controller_lease: Option<u32>,
    pub(super) mirrors: Vec<MirrorScreen>,
    keyframe: Option<Vec<u8>>,
    mirror_gens: Vec<(u8, Generations)>,
    pub(super) scenes: Vec<SceneScreen>,
    buttons: Vec<ButtonInfo>,
    pending_remote: VecDeque<RemoteInput>,
    pending_buttons: VecDeque<RemoteButtonInput>,
    cancel_remote: bool,
    snapshot_requests: u64,
    /// The last active remote view went away and a `RemoteOnly` policy still owes a restore.
    remote_idle_pending: bool,
}

impl Hub {
    pub const fn new() -> Self {
        Self {
            topology: Topology::new(),
            next_view: 1,
            views: Vec::new(),
            controller_lease: None,
            mirrors: Vec::new(),
            keyframe: None,
            mirror_gens: Vec::new(),
            scenes: Vec::new(),
            buttons: Vec::new(),
            pending_remote: VecDeque::new(),
            pending_buttons: VecDeque::new(),
            cancel_remote: false,
            snapshot_requests: 0,
            remote_idle_pending: false,
        }
    }

    /// Replaces the physical-button capability list reported in `ready`.
    pub fn set_buttons(&mut self, buttons: Vec<ButtonInfo>) {
        self.buttons = buttons;
    }

    pub fn buttons(&self) -> Vec<ButtonInfo> {
        self.buttons.clone()
    }

    pub fn topology(&self) -> &Topology {
        &self.topology
    }

    pub fn current_generations(&self, screen_id: u8) -> Option<Generations> {
        self.topology.presentation(screen_id).map(generations_of)
    }

    pub fn current_generations_for_view(&self, view: u32) -> Option<Generations> {
        let state = self
            .views
            .iter()
            .find(|state| state.id == view && !state.detached)?;
        self.current_generations(state.screen_id)
    }

    pub(super) fn sync_topology(&mut self, topology: Topology) {
        if self.topology == topology {
            return;
        }
        let previous = self.topology;
        self.topology = topology;
        let had_active = self.views.iter().any(|view| !view.detached);
        let mut removed = false;
        for view in &mut self.views {
            if self.topology.screen(view.screen_id).is_none() {
                if !view.detached {
                    removed = true;
                }
                view.detached = true;
                view.clear_held();
            } else {
                let before = previous.presentation(view.screen_id).map(generations_of);
                let after = self
                    .topology
                    .presentation(view.screen_id)
                    .map(generations_of);
                if before
                    .zip(after)
                    .is_none_or(|(before, after)| !same_structure(before, after))
                {
                    view.clear_held();
                }
            }
        }
        if had_active && !self.views.iter().any(|view| !view.detached) {
            self.remote_idle_pending = true;
        }
        if removed || previous.topology_gen() != topology.topology_gen() {
            self.cancel_remote = true;
            self.pending_remote.clear();
            self.pending_buttons.clear();
        }
        self.mirrors
            .retain(|screen| self.topology.screen(screen.screen_id()).is_some());
        self.scenes
            .retain(|screen| self.topology.screen(screen.screen_id()).is_some());
        if self.controller_lease.is_some_and(|owner| {
            !self
                .views
                .iter()
                .any(|view| view.id == owner && !view.detached)
        }) {
            self.controller_lease = None;
        }
    }

    pub const fn controller_lease(&self) -> Option<u32> {
        self.controller_lease
    }

    /// Single controller lease: taking it from another view cancels that view's held contact.
    fn claim_controller(&mut self, view: u32) {
        if self.controller_lease == Some(view) {
            return;
        }
        if let Some(previous) = self.controller_lease {
            if let Some(state) = self.views.iter_mut().find(|state| state.id == previous) {
                state.clear_held();
            }
            self.pending_buttons.clear();
            self.cancel_remote = true;
        }
        self.controller_lease = Some(view);
    }

    fn active_view(&self, view: u32) -> Option<&ViewState> {
        self.views
            .iter()
            .find(|state| state.id == view && !state.detached)
    }

    fn current_for_view(&self, view: u32) -> Result<(u8, Generations), InputError> {
        let state = self.active_view(view).ok_or(InputError::Detached)?;
        let current = self
            .current_generations(state.screen_id)
            .ok_or(InputError::Detached)?;
        Ok((state.screen_id, current))
    }

    fn clear_held_for_view(&mut self, view: u32) {
        if let Some(state) = self.views.iter_mut().find(|state| state.id == view) {
            state.clear_held();
        }
    }

    fn accept_input_seq(&mut self, view: u32, seq: u32) -> Result<(), InputError> {
        let state = self
            .views
            .iter_mut()
            .find(|state| state.id == view && !state.detached)
            .ok_or(InputError::Detached)?;
        if state.input_seq_seen && seq <= state.last_input_seq {
            return Err(InputError::Stale);
        }
        state.input_seq_seen = true;
        state.last_input_seq = seq;
        Ok(())
    }

    fn mirror_mut(&mut self, screen_id: u8) -> Option<&mut MirrorScreen> {
        self.mirrors
            .iter_mut()
            .find(|screen| screen.screen_id() == screen_id)
    }

    fn scene_mut(&mut self, screen_id: u8) -> Option<&mut SceneScreen> {
        self.scenes
            .iter_mut()
            .find(|screen| screen.screen_id() == screen_id)
    }

    fn push(view: &mut ViewState, frame: Outgoing) {
        if view.queue.len() >= MAX_OUTBOX {
            view.queue.pop_front();
        }
        view.queue.push_back(frame);
    }

    fn push_to(&mut self, view: u32, frame: Outgoing) {
        if let Some(state) = self.views.iter_mut().find(|state| state.id == view) {
            Self::push(state, frame);
        }
    }

    fn push_text(&mut self, view: u32, text: String) {
        if let Some(state) = self
            .views
            .iter_mut()
            .find(|state| state.id == view && !state.detached)
            && state.texts.len() < MAX_OUTBOX
        {
            state.texts.push_back(text);
        }
    }

    pub fn take_text(&mut self, view: u32) -> Option<String> {
        self.views
            .iter_mut()
            .find(|state| state.id == view)
            .and_then(|state| state.texts.pop_front())
    }

    fn push_many(&mut self, outgoing: Vec<(u32, Outgoing)>) {
        for (view, frame) in outgoing {
            self.push_to(view, frame);
        }
    }

    /// Attaches a view to a screen; unknown screens and stale generations are refused.
    pub fn attach(
        &mut self,
        form: Form,
        screen_id: u8,
        generations: Generations,
        caps: u32,
    ) -> Result<(u32, Generations, u32), AttachError> {
        self.attach_with_mirror(form, screen_id, generations, caps, None)
    }

    /// Like [`Self::attach`], also consuming a negotiated mirror configuration.
    pub fn attach_with_mirror(
        &mut self,
        form: Form,
        screen_id: u8,
        generations: Generations,
        caps: u32,
        mirror_config: Option<wire::MirrorConfig>,
    ) -> Result<(u32, Generations, u32), AttachError> {
        if self.topology.screen(screen_id).is_none() {
            return Err(AttachError::Unsupported);
        }
        let current = self
            .current_generations(screen_id)
            .ok_or(AttachError::Unsupported)?;
        if !wire::generations_match(&generations, &current) {
            return Err(AttachError::Unsupported);
        }
        let negotiated = wire::negotiate(form.device_caps(), caps);
        if form == Form::Scene && negotiated & wire::CAP_SCENE == 0 {
            return Err(AttachError::Capability);
        }
        let view = self.next_view;
        self.next_view = self.next_view.wrapping_add(1).max(1);
        self.views.push(ViewState {
            id: view,
            form,
            screen_id,
            caps: negotiated,
            queue: VecDeque::new(),
            texts: VecDeque::new(),
            detached: false,
            last_input_seq: 0,
            input_seq_seen: false,
            held_pointers: [0; 8],
            held_buttons: 0,
        });
        let mut outgoing: Vec<(u32, Outgoing)> = Vec::new();
        let mut snapshot_requested = false;
        let mut config_updates: Vec<(u32, String)> = Vec::new();
        match form {
            Form::Mirror => {
                let desired = if negotiated & wire::CAP_MIRROR_CONFIG != 0 {
                    Some(
                        mirror_config
                            .unwrap_or(wire::MirrorConfig::DEFAULT)
                            .clamped(),
                    )
                } else {
                    None
                };
                if let Some(screen) = self.mirror_mut(screen_id) {
                    let before = screen.effective_config();
                    let targets = screen.configurable_views();
                    screen.add_view_with_config(view, desired);
                    config_updates = mirror_config_updates(screen, before, targets);
                } else {
                    let mut screen = MirrorScreen::new(screen_id);
                    screen.add_view_with_config(view, desired);
                    self.mirrors.push(screen);
                }
                capture::acquire(screen_id);
            }
            Form::Scene => {
                if let Some(screen) = self.scene_mut(screen_id) {
                    if !screen.add_view(view, negotiated) {
                        return Err(AttachError::Capability);
                    }
                    if let Some((target, seq, chunk)) = screen.replay(view, current) {
                        outgoing.push((target, scene_outgoing(seq, current, &chunk)));
                    }
                    if !screen.has_baseline() {
                        snapshot_requested = true;
                    }
                } else {
                    let mut screen = SceneScreen::new(screen_id);
                    if !screen.add_view(view, negotiated) {
                        return Err(AttachError::Capability);
                    }
                    self.scenes.push(screen);
                    snapshot_requested = true;
                }
            }
        }
        if snapshot_requested {
            self.request_snapshot(screen_id);
        }
        self.push_many(outgoing);
        for (target, text) in config_updates {
            self.push_text(target, text);
        }
        self.remote_idle_pending = false;
        Ok((view, current, negotiated))
    }

    fn request_snapshot(&mut self, screen_id: u8) {
        if screen_id < 64 {
            self.snapshot_requests |= 1u64 << screen_id;
        }
    }

    pub fn take_snapshot_request(&mut self, screen_id: u8) -> bool {
        if screen_id >= 64 {
            return false;
        }
        let bit = 1u64 << screen_id;
        let requested = self.snapshot_requests & bit != 0;
        self.snapshot_requests &= !bit;
        requested
    }

    /// Detaches one view and cancels its held remote contact.
    pub fn detach(&mut self, view: u32) {
        let Some(index) = self.views.iter().position(|state| state.id == view) else {
            return;
        };
        let had_active = self.views.iter().any(|state| !state.detached);
        let state = self.views.remove(index);
        if had_active && !self.views.iter().any(|state| !state.detached) {
            self.remote_idle_pending = true;
        }
        if self.controller_lease == Some(view) {
            self.controller_lease = None;
        }
        self.cancel_remote = true;
        self.pending_buttons.clear();
        match state.form {
            Form::Mirror => {
                let config_updates = self
                    .mirror_mut(state.screen_id)
                    .map(|screen| {
                        let before = screen.effective_config();
                        screen.remove_view(view);
                        let targets = screen.configurable_views();
                        mirror_config_updates(screen, before, targets)
                    })
                    .unwrap_or_default();
                for (target, text) in config_updates {
                    self.push_text(target, text);
                }
                capture::release(state.screen_id);
            }
            Form::Scene => {
                if let Some(screen) = self.scene_mut(state.screen_id) {
                    screen.detach(view);
                }
            }
        }
    }

    pub fn view_detached(&self, view: u32) -> bool {
        self.views
            .iter()
            .find(|state| state.id == view)
            .is_none_or(|state| state.detached)
    }

    pub fn take_outgoing(&mut self, view: u32) -> Option<Outgoing> {
        self.views
            .iter_mut()
            .find(|state| state.id == view)
            .and_then(|state| state.queue.pop_front())
    }

    /// Accepts an ACK for the in-flight frame of one view and queues whatever became ready.
    pub fn ack(&mut self, view: u32, seq: u16) -> bool {
        let Some(state) = self.active_view(view) else {
            return false;
        };
        let (screen_id, form) = (state.screen_id, state.form);
        let Some(generations) = self.current_generations(screen_id) else {
            return false;
        };
        match form {
            Form::Mirror => {
                let outgoing = {
                    let Some(screen) = self.mirror_mut(screen_id) else {
                        return false;
                    };
                    if screen.flow(view).and_then(|w| w.inflight()) != Some(seq) {
                        return false;
                    }
                    screen.ack(view, seq).map(|(next_seq, frame)| {
                        (view, mirror_outgoing(next_seq, generations, &frame))
                    })
                };
                if let Some((target, frame)) = outgoing {
                    self.push_to(target, frame);
                }
                true
            }
            Form::Scene => {
                let (send, request) = {
                    let Some(screen) = self.scene_mut(screen_id) else {
                        return false;
                    };
                    if !screen.accepting_ack(view, seq) {
                        return false;
                    }
                    let send = screen.ack(view, seq);
                    (send, screen.needs_snapshot())
                };
                if request {
                    self.request_snapshot(screen_id);
                }
                if let Some((target, next_seq, chunk)) = send {
                    let frame = scene_outgoing(next_seq, generations, &chunk);
                    self.push_to(target, frame);
                }
                true
            }
        }
    }

    /// Times out the in-flight frame of one view and retransmits or advances it.
    pub fn timeout(&mut self, view: u32) -> bool {
        let Some(state) = self.active_view(view) else {
            return false;
        };
        let (screen_id, form) = (state.screen_id, state.form);
        let Some(generations) = self.current_generations(screen_id) else {
            return false;
        };
        match form {
            Form::Mirror => {
                let outgoing = {
                    let Some(screen) = self.mirror_mut(screen_id) else {
                        return false;
                    };
                    let Some(seq) = screen.flow(view).and_then(|w| w.inflight()) else {
                        return false;
                    };
                    screen.timeout(view, seq).map(|(next_seq, frame)| {
                        (view, mirror_outgoing(next_seq, generations, &frame))
                    })
                };
                if let Some((target, frame)) = outgoing {
                    self.push_to(target, frame);
                }
                true
            }
            Form::Scene => {
                let send = {
                    let Some(screen) = self.scene_mut(screen_id) else {
                        return false;
                    };
                    let Some(seq) = screen.view_inflight(view) else {
                        return false;
                    };
                    screen.timeout(view, seq)
                };
                if let Some((target, next_seq, chunk)) = send {
                    let frame = scene_outgoing(next_seq, generations, &chunk);
                    self.push_to(target, frame);
                }
                true
            }
        }
    }

    pub fn accepts_generations(&self, view: u32, generations: Generations) -> bool {
        let Some(state) = self
            .views
            .iter()
            .find(|state| state.id == view && !state.detached)
        else {
            return false;
        };
        self.current_generations(state.screen_id)
            .is_some_and(|current| wire::generations_match(&current, &generations))
    }

    pub fn renegotiate(&mut self, view: u32, caps: u32) -> bool {
        let Some(state) = self.views.iter().find(|state| state.id == view) else {
            return false;
        };
        if state.form != Form::Scene {
            return false;
        }
        let screen_id = state.screen_id;
        let Some(generations) = self.current_generations(screen_id) else {
            return false;
        };
        let negotiated = wire::negotiate(Form::Scene.device_caps(), caps);
        let send = {
            let Some(screen) = self.scene_mut(screen_id) else {
                return true;
            };
            if !screen.renegotiate(view, negotiated) {
                return false;
            }
            screen.replay(view, generations)
        };
        if let Some((target, seq, chunk)) = send {
            let frame = scene_outgoing(seq, generations, &chunk);
            self.push_to(target, frame);
        }
        true
    }

    /// Effective mirror configuration for a view that negotiated configuration support.
    pub fn mirror_config(&self, view: u32) -> Option<wire::MirrorConfig> {
        let state = self.active_view(view)?;
        if state.form != Form::Mirror || state.caps & wire::CAP_MIRROR_CONFIG == 0 {
            return None;
        }
        self.mirrors
            .iter()
            .find(|screen| screen.screen_id() == state.screen_id)
            .map(|screen| screen.effective_config())
    }

    /// Updates the shared mirror config and broadcasts the effective value to configured views.
    pub fn configure_mirror(
        &mut self,
        view: u32,
        config: wire::MirrorConfig,
    ) -> Result<wire::MirrorConfig, MirrorConfigError> {
        let Some(state) = self.active_view(view) else {
            return Err(MirrorConfigError::Unsupported);
        };
        if state.form != Form::Mirror {
            return Err(MirrorConfigError::Unsupported);
        }
        if state.caps & wire::CAP_MIRROR_CONFIG == 0 {
            return Err(MirrorConfigError::Capability);
        }
        let screen_id = state.screen_id;
        let mut updates = Vec::new();
        let effective = {
            let Some(screen) = self.mirror_mut(screen_id) else {
                return Err(MirrorConfigError::Unsupported);
            };
            let before = screen.effective_config();
            let Some(after) = screen.set_view_config(view, config) else {
                return Err(MirrorConfigError::Unsupported);
            };
            let text = wire::encode_config(&after);
            if after != before {
                for target in screen.configurable_views() {
                    updates.push((target, text.clone()));
                }
            } else {
                updates.push((view, text));
            }
            after
        };
        for (target, text) in updates {
            self.push_text(target, text);
        }
        Ok(effective)
    }

    /// Routes one client pointer into the device input queue after generation/sequence checks.
    pub fn pointer(
        &mut self,
        view: u32,
        generations: Generations,
        input: PointerInput,
    ) -> Result<(), InputError> {
        let (screen_id, current) = self.current_for_view(view)?;
        if !same_structure(current, generations) {
            self.clear_held_for_view(view);
            return Err(InputError::Stale);
        }
        let id = input.id & 0x7f;
        let continuing = !matches!(input.phase, PointerPhase::Down)
            && self
                .views
                .iter()
                .find(|state| state.id == view)
                .is_some_and(|state| state.pointer_held(id));
        if !matches!(input.phase, PointerPhase::Down) && !continuing {
            return Err(InputError::Stale);
        }
        if generations.state_epoch != current.state_epoch && !continuing {
            return Err(InputError::Stale);
        }
        self.accept_input_seq(view, input.seq)?;
        self.claim_controller(view);
        if let Some(state) = self.views.iter_mut().find(|state| state.id == view) {
            state.set_pointer_held(
                id,
                !matches!(input.phase, PointerPhase::Up | PointerPhase::Cancel),
            );
        }
        let at_ms = embassy_time::Instant::now().as_millis();
        let event = pointer_touch(input);
        self.pending_remote.push_back(RemoteInput::new(
            screen_id,
            generations.topology_gen,
            generations.viewport_gen,
            generations.layout_gen,
            generations.state_epoch,
            at_ms,
            event,
        ));
        Ok(())
    }

    /// Routes one remote button edge after capability, generation and sequence checks.
    pub fn button(
        &mut self,
        view: u32,
        generations: Generations,
        input: ButtonInput,
    ) -> Result<(), InputError> {
        let (screen_id, current) = self.current_for_view(view)?;
        if !same_structure(current, generations) {
            self.clear_held_for_view(view);
            return Err(InputError::Stale);
        }
        if !self.buttons.iter().any(|button| button.id == input.id) {
            return Err(InputError::BadRequest);
        }
        let pressed = matches!(input.phase, ButtonPhase::Down);
        let continuing = !pressed
            && self
                .views
                .iter()
                .find(|state| state.id == view)
                .is_some_and(|state| state.button_held(input.id));
        if !pressed && !continuing {
            return Err(InputError::Stale);
        }
        if generations.state_epoch != current.state_epoch && !continuing {
            return Err(InputError::Stale);
        }
        self.accept_input_seq(view, input.seq)?;
        self.claim_controller(view);
        if let Some(state) = self.views.iter_mut().find(|state| state.id == view) {
            state.set_button_held(input.id, pressed);
        }
        let at_ms = embassy_time::Instant::now().as_millis();
        self.pending_buttons.push_back(RemoteButtonInput::new(
            screen_id,
            generations.topology_gen,
            generations.viewport_gen,
            generations.layout_gen,
            generations.state_epoch,
            at_ms,
            input.id,
            matches!(input.phase, ButtonPhase::Down),
        ));
        Ok(())
    }

    pub fn next_remote(&mut self) -> Option<RemoteInput> {
        self.pending_remote.pop_front()
    }

    pub fn next_remote_button(&mut self) -> Option<RemoteButtonInput> {
        self.pending_buttons.pop_front()
    }

    pub fn take_remote_cancel(&mut self) -> bool {
        core::mem::take(&mut self.cancel_remote)
    }

    /// Takes the one-shot notice that the last active remote view detached.
    pub fn take_remote_idle(&mut self) -> bool {
        core::mem::take(&mut self.remote_idle_pending)
    }

    pub fn has_scene_demand(&self) -> bool {
        self.scenes.iter().any(|screen| screen.has_demand())
    }

    pub fn has_demand(&self, screen_id: u8) -> bool {
        self.mirrors
            .iter()
            .any(|screen| screen.screen_id() == screen_id && screen.has_demand())
            || self
                .scenes
                .iter()
                .any(|screen| screen.screen_id() == screen_id && screen.has_demand())
    }

    /// Offers one painted frame to mirror views; zero demand or no view costs no encode.
    pub fn offer_frame(&mut self, frame: CapturedFrame<'_>) {
        if !capture::wanted(frame.screen_id) {
            return;
        }
        let Some(generations) = self.current_generations(frame.screen_id) else {
            return;
        };
        let first = self
            .mirror_gens
            .iter()
            .find(|(id, _)| *id == frame.screen_id)
            .is_none_or(|(_, seen)| *seen != generations);
        let buffer = self
            .keyframe
            .get_or_insert_with(|| alloc::vec![0u8; mirror::KEYFRAME_MAX_BYTES]);
        let Some(screen) = self
            .mirrors
            .iter_mut()
            .find(|screen| screen.screen_id() == frame.screen_id)
        else {
            return;
        };
        if !screen.has_demand() {
            return;
        }
        let sent = screen.capture(
            frame.frame,
            frame.width,
            frame.height,
            frame.damage,
            first,
            frame.at_ms,
            buffer,
        );
        let outgoing: Vec<(u32, Outgoing)> = sent
            .into_iter()
            .map(|(view, seq, encoded)| (view, mirror_outgoing(seq, generations, &encoded)))
            .collect();
        if let Some(slot) = self
            .mirror_gens
            .iter_mut()
            .find(|(id, _)| *id == frame.screen_id)
        {
            slot.1 = generations;
        } else {
            self.mirror_gens.push((frame.screen_id, generations));
        }
        self.push_many(outgoing);
    }

    /// Publishes the frame snapshot to every scene view watching this screen.
    pub fn offer_snapshot(&mut self, screen_id: u8, snapshot: &FrameSnapshot) {
        self.offer_snapshot_with_pixels(screen_id, snapshot, None, FrameOverrides::default());
    }

    /// Like [`Self::offer_snapshot`], also passing scene camera pixels and paint-time overrides.
    pub fn offer_snapshot_with_pixels(
        &mut self,
        screen_id: u8,
        snapshot: &FrameSnapshot,
        pixels: Option<ScenePixels<'_>>,
        overrides: FrameOverrides,
    ) {
        #[cfg(not(feature = "page-model"))]
        {
            let _ = (screen_id, snapshot, pixels, overrides);
        }
        #[cfg(feature = "page-model")]
        {
            let Some(presentation) = self.topology.presentation(screen_id) else {
                return;
            };
            let need_scene = self
                .scenes
                .iter()
                .any(|screen| screen.screen_id() == screen_id && screen.has_demand());
            if !need_scene {
                return;
            }
            let mut overrides = overrides;
            overrides.screen_size = Some((presentation.width, presentation.height));
            let generations = generations_of(presentation);
            let sends = self
                .scene_mut(screen_id)
                .map(|screen| screen.update(snapshot, generations, pixels, &overrides))
                .unwrap_or_default();
            for (target, seq, chunk) in sends {
                let frame = scene_outgoing(seq, generations, &chunk);
                self.push_to(target, frame);
            }
        }
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

fn same_structure(a: Generations, b: Generations) -> bool {
    a.screen_id == b.screen_id
        && a.topology_gen == b.topology_gen
        && a.viewport_gen == b.viewport_gen
        && a.layout_gen == b.layout_gen
}

fn generations_of(presentation: iot_core::ui::Presentation) -> Generations {
    Generations::new(
        presentation.screen_id,
        presentation.topology_gen,
        presentation.viewport_gen,
        presentation.layout_gen,
        presentation.state_epoch,
    )
}

fn mirror_config_updates(
    screen: &MirrorScreen,
    before: wire::MirrorConfig,
    targets: Vec<u32>,
) -> Vec<(u32, String)> {
    let after = screen.effective_config();
    if after == before {
        return Vec::new();
    }
    let text = wire::encode_config(&after);
    targets
        .into_iter()
        .map(|target| (target, text.clone()))
        .collect()
}

fn pointer_touch(input: PointerInput) -> TouchEvent {
    let status = match input.phase {
        PointerPhase::Down => TouchStatus::Down,
        PointerPhase::Move => TouchStatus::Contact,
        PointerPhase::Up | PointerPhase::Cancel => TouchStatus::Release,
    };
    let mut points = [TouchPoint {
        id: 0,
        x: 0,
        y: 0,
        status: TouchStatus::Release,
    }; MAX_TOUCH_POINTS];
    points[0] = TouchPoint {
        id: input.id & 0x7f,
        x: input.x.max(0) as u16,
        y: input.y.max(0) as u16,
        status,
    };
    TouchEvent { points, len: 1 }
}

fn mirror_outgoing(
    seq: u16,
    generations: Generations,
    frame: &super::mirror::MirrorFrame,
) -> Outgoing {
    Outgoing {
        kind: match frame.kind {
            MirrorKind::Keyframe => FrameKind::Keyframe,
            MirrorKind::Raw => FrameKind::PatchRaw,
        },
        seq,
        generations,
        payload: Payload::from_vec(frame.bytes.clone()),
    }
}

fn scene_outgoing(seq: u16, generations: Generations, chunk: &SceneChunk) -> Outgoing {
    Outgoing {
        kind: chunk.kind,
        seq,
        generations,
        payload: chunk.payload.clone(),
    }
}

/// Handle the entry builds once and passes down; each view's session lives behind it.
pub struct RemoteHub {
    inner: Mutex<CriticalSectionRawMutex, RefCell<Hub>>,
}

impl RemoteHub {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(RefCell::new(Hub::new())),
        }
    }

    fn with_mut<R>(&self, f: impl FnOnce(&mut Hub) -> R) -> R {
        self.inner.lock(|hub| f(&mut hub.borrow_mut()))
    }

    fn with<R>(&self, f: impl FnOnce(&Hub) -> R) -> R {
        self.inner.lock(|hub| f(&hub.borrow()))
    }

    pub fn sync_topology(&self, topology: Topology) {
        self.with_mut(|hub| hub.sync_topology(topology));
    }

    pub fn current_generations(&self, screen_id: u8) -> Option<Generations> {
        self.with(|hub| hub.current_generations(screen_id))
    }

    pub fn current_generations_for_view(&self, view: u32) -> Option<Generations> {
        self.with(|hub| hub.current_generations_for_view(view))
    }

    pub fn attach(
        &self,
        form: Form,
        screen_id: u8,
        generations: Generations,
        caps: u32,
    ) -> Result<(u32, Generations, u32), AttachError> {
        self.with_mut(|hub| hub.attach(form, screen_id, generations, caps))
    }

    pub fn attach_with_mirror(
        &self,
        form: Form,
        screen_id: u8,
        generations: Generations,
        caps: u32,
        mirror_config: Option<wire::MirrorConfig>,
    ) -> Result<(u32, Generations, u32), AttachError> {
        self.with_mut(|hub| {
            hub.attach_with_mirror(form, screen_id, generations, caps, mirror_config)
        })
    }

    pub fn detach(&self, view: u32) {
        self.with_mut(|hub| hub.detach(view))
    }

    pub fn view_detached(&self, view: u32) -> bool {
        self.with(|hub| hub.view_detached(view))
    }

    pub fn controller_lease(&self) -> Option<u32> {
        self.with(|hub| hub.controller_lease())
    }

    pub fn take_outgoing(&self, view: u32) -> Option<Outgoing> {
        self.with_mut(|hub| hub.take_outgoing(view))
    }

    pub fn ack(&self, view: u32, seq: u16) -> bool {
        self.with_mut(|hub| hub.ack(view, seq))
    }

    pub fn timeout(&self, view: u32) -> bool {
        self.with_mut(|hub| hub.timeout(view))
    }

    pub fn accepts_generations(&self, view: u32, generations: Generations) -> bool {
        self.with(|hub| hub.accepts_generations(view, generations))
    }

    pub fn renegotiate(&self, view: u32, caps: u32) -> bool {
        self.with_mut(|hub| hub.renegotiate(view, caps))
    }

    pub fn mirror_config(&self, view: u32) -> Option<wire::MirrorConfig> {
        self.with(|hub| hub.mirror_config(view))
    }

    pub fn configure_mirror(
        &self,
        view: u32,
        config: wire::MirrorConfig,
    ) -> Result<wire::MirrorConfig, MirrorConfigError> {
        self.with_mut(|hub| hub.configure_mirror(view, config))
    }

    pub fn take_text(&self, view: u32) -> Option<String> {
        self.with_mut(|hub| hub.take_text(view))
    }

    pub fn pointer(
        &self,
        view: u32,
        generations: Generations,
        input: PointerInput,
    ) -> Result<(), InputError> {
        self.with_mut(|hub| hub.pointer(view, generations, input))
    }

    pub fn button(
        &self,
        view: u32,
        generations: Generations,
        input: ButtonInput,
    ) -> Result<(), InputError> {
        self.with_mut(|hub| hub.button(view, generations, input))
    }

    pub fn buttons(&self) -> Vec<ButtonInfo> {
        self.with(|hub| hub.buttons())
    }

    pub fn set_buttons(&self, buttons: Vec<ButtonInfo>) {
        self.with_mut(|hub| hub.set_buttons(buttons));
    }

    pub fn next_remote(&self) -> Option<RemoteInput> {
        self.with_mut(|hub| hub.next_remote())
    }

    pub fn next_remote_button(&self) -> Option<RemoteButtonInput> {
        self.with_mut(|hub| hub.next_remote_button())
    }

    pub fn take_remote_cancel(&self) -> bool {
        self.with_mut(|hub| hub.take_remote_cancel())
    }

    pub fn take_remote_idle(&self) -> bool {
        self.with_mut(|hub| hub.take_remote_idle())
    }

    pub fn has_scene_demand(&self) -> bool {
        self.with(|hub| hub.has_scene_demand())
    }

    pub fn has_demand(&self, screen_id: u8) -> bool {
        self.with(|hub| hub.has_demand(screen_id))
    }

    pub fn take_snapshot_request(&self, screen_id: u8) -> bool {
        self.with_mut(|hub| hub.take_snapshot_request(screen_id))
    }

    pub fn offer_frame(&self, frame: CapturedFrame<'_>) {
        self.with_mut(|hub| hub.offer_frame(frame));
    }

    pub fn offer_snapshot(&self, screen_id: u8, snapshot: &FrameSnapshot) {
        self.with_mut(|hub| hub.offer_snapshot(screen_id, snapshot));
    }

    pub fn offer_snapshot_with_pixels(
        &self,
        screen_id: u8,
        snapshot: &FrameSnapshot,
        pixels: Option<ScenePixels<'_>>,
        overrides: FrameOverrides,
    ) {
        self.with_mut(|hub| hub.offer_snapshot_with_pixels(screen_id, snapshot, pixels, overrides));
    }
}

impl Default for RemoteHub {
    fn default() -> Self {
        Self::new()
    }
}

/// Shared error encoder for channel handlers, kept here so transport code never owns protocol.
pub fn encode_error(code: ErrorCode, generations: Option<Generations>) -> alloc::string::String {
    wire::encode_error(code, generations.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::super::wire::{CAP_JPEG, CAP_RAW565, CAP_SCENE};
    use super::*;
    use iot_core::drivers::input::{TouchPoint, TouchStatus};
    use iot_core::drivers::surface::DamageRect;
    use iot_core::ui::{ScreenRect, Topology};

    fn gens(hub: &Hub, screen: u8) -> Generations {
        hub.current_generations(screen).expect("known screen")
    }

    fn hub_with_virtual(extra: u8, width: u16, height: u16) -> (Hub, u8, Generations) {
        let mut topology = Topology::new();
        let mut id = 0u8;
        for _ in 0..extra {
            id = topology
                .add_virtual(width, height, ScreenRect::new(320, 0, width, height))
                .expect("virtual slot");
        }
        let mut hub = Hub::new();
        hub.sync_topology(topology);
        let current = gens(&hub, id);
        (hub, id, current)
    }

    fn frame(screen: u8, width: usize, height: usize, bytes: &[u8]) -> CapturedFrame<'_> {
        CapturedFrame {
            screen_id: screen,
            frame: bytes,
            width,
            height,
            damage: iot_core::drivers::surface::FrameDamage::FULL,
            at_ms: 10,
        }
    }

    #[test]
    fn attach_rejects_unknown_screens_and_stale_generations() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        assert_eq!(
            hub.attach(Form::Mirror, 3, current, 0xffff_ffff),
            Err(AttachError::Unsupported)
        );
        let mut stale = current;
        stale.state_epoch += 1;
        assert_eq!(
            hub.attach(Form::Mirror, 0, stale, CAP_RAW565),
            Err(AttachError::Unsupported)
        );
        {
            let (view, ready, caps) = hub
                .attach(Form::Mirror, 0, current, CAP_RAW565)
                .expect("attached");
            assert_eq!(ready, current);
            assert_eq!(caps, CAP_RAW565);
            assert!(!hub.view_detached(view));
            assert!(hub.take_outgoing(view).is_none());
            hub.detach(view);
            assert!(hub.view_detached(view));
        }
    }

    #[test]
    fn mirror_fans_out_one_encode_and_keeps_independent_ack_windows() {
        let _capture = super::super::capture_test_lock();
        let (mut hub, screen, current) = hub_with_virtual(1, 160, 120);
        let (first, _, _) = hub
            .attach(Form::Mirror, screen, current, CAP_JPEG)
            .expect("first");
        let (second, _, _) = hub
            .attach(Form::Mirror, screen, current, CAP_JPEG)
            .expect("second");
        assert!(capture::wanted(screen));
        let pixels = alloc::vec![0u8; 160 * 120 * 2];
        hub.offer_frame(frame(screen, 160, 120, &pixels));
        let a = hub.take_outgoing(first).expect("first gets keyframe");
        let b = hub.take_outgoing(second).expect("second gets keyframe");
        assert_eq!(a.kind, FrameKind::Keyframe);
        assert_eq!(b.kind, FrameKind::Keyframe);
        assert_eq!(a.payload, b.payload, "shared encoded bytes");
        assert_eq!(a.seq, b.seq);
        assert_eq!(hub.mirrors[0].encoded(), 1, "encoded once for both views");
        assert!(
            hub.take_outgoing(first).is_none(),
            "single in-flight per view"
        );

        hub.offer_frame(frame(screen, 160, 120, &pixels));
        assert!(hub.take_outgoing(first).is_none(), "latest waits for ack");

        // ACK first view, not second: its buffered damage waits for the next capture and
        // only the first view advances while the second still holds its in-flight frame.
        assert!(hub.ack(first, a.seq));
        assert!(hub.take_outgoing(first).is_none(), "no capture in between");
        hub.offer_frame(frame(screen, 160, 120, &pixels));
        let next = hub.take_outgoing(first).expect("ready view advances");
        assert!(next.seq > a.seq);
        assert!(
            hub.take_outgoing(second).is_none(),
            "second remains in flight"
        );
        assert_eq!(hub.mirrors[0].encoded(), 2);

        assert!(hub.timeout(second));
        let resend = hub.take_outgoing(second).expect("timeout retransmits");
        assert_eq!(resend.kind, FrameKind::Keyframe);
        assert!(hub.ack(second, resend.seq));
        hub.detach(first);
        hub.detach(second);
        assert!(!capture::wanted(screen));
    }

    #[test]
    fn mirror_config_negotiation_returns_effective_and_rejects_legacy_requests() {
        let _capture = super::super::capture_test_lock();
        let (mut hub, screen, current) = hub_with_virtual(3, 160, 120);
        let legacy_caps = CAP_RAW565 | CAP_JPEG;
        let config_caps = legacy_caps | wire::CAP_MIRROR_CONFIG;

        let (legacy, _, legacy_negotiated) = hub
            .attach_with_mirror(
                Form::Mirror,
                screen,
                current,
                legacy_caps,
                Some(wire::MirrorConfig {
                    quality: 20,
                    max_fps: 2,
                }),
            )
            .expect("legacy view");
        assert_eq!(legacy_negotiated, legacy_caps);
        assert_eq!(hub.mirror_config(legacy), None);
        assert_eq!(
            hub.configure_mirror(legacy, wire::MirrorConfig::DEFAULT),
            Err(MirrorConfigError::Capability)
        );
        assert!(hub.take_text(legacy).is_none());

        let (first, _, _) = hub
            .attach_with_mirror(
                Form::Mirror,
                screen,
                current,
                config_caps,
                Some(wire::MirrorConfig {
                    quality: 120,
                    max_fps: 0,
                }),
            )
            .expect("configured view");
        assert_eq!(
            hub.mirror_config(first),
            Some(wire::MirrorConfig {
                quality: wire::MIRROR_MAX_QUALITY,
                max_fps: wire::MIRROR_MIN_FPS,
            })
        );
        assert!(
            hub.take_text(first).is_none(),
            "ready carries the initial effective config"
        );

        let (second, _, _) = hub
            .attach_with_mirror(
                Form::Mirror,
                screen,
                current,
                config_caps,
                Some(wire::MirrorConfig {
                    quality: 50,
                    max_fps: 20,
                }),
            )
            .expect("second configured view");
        assert_eq!(
            hub.take_text(first),
            Some(wire::encode_config(&wire::MirrorConfig {
                quality: 50,
                max_fps: wire::MIRROR_MIN_FPS,
            }))
        );
        assert_eq!(
            hub.mirror_config(second),
            Some(wire::MirrorConfig {
                quality: 50,
                max_fps: wire::MIRROR_MIN_FPS,
            })
        );

        assert_eq!(
            hub.configure_mirror(
                first,
                wire::MirrorConfig {
                    quality: 40,
                    max_fps: 10,
                }
            ),
            Ok(wire::MirrorConfig {
                quality: 40,
                max_fps: 10,
            })
        );
        let expected = wire::encode_config(&wire::MirrorConfig {
            quality: 40,
            max_fps: 10,
        });
        assert_eq!(hub.take_text(first), Some(expected.clone()));
        assert_eq!(hub.take_text(second), Some(expected.clone()));
        assert!(
            hub.configure_mirror(
                first,
                wire::MirrorConfig {
                    quality: 40,
                    max_fps: 10
                }
            )
            .is_ok()
        );
        assert_eq!(hub.take_text(first), Some(expected));
        assert!(
            hub.take_text(second).is_none(),
            "unchanged effective config is not broadcast"
        );

        assert_eq!(
            hub.configure_mirror(
                second,
                wire::MirrorConfig {
                    quality: 30,
                    max_fps: 20,
                }
            ),
            Ok(wire::MirrorConfig {
                quality: 30,
                max_fps: 10,
            })
        );
        let limiting = wire::encode_config(&wire::MirrorConfig {
            quality: 30,
            max_fps: 10,
        });
        assert_eq!(hub.take_text(first), Some(limiting.clone()));
        assert_eq!(hub.take_text(second), Some(limiting));

        hub.detach(second);
        assert_eq!(
            hub.take_text(first),
            Some(wire::encode_config(&wire::MirrorConfig {
                quality: 40,
                max_fps: 10,
            }))
        );
        hub.detach(first);
        hub.detach(legacy);
        assert_eq!(hub.mirror_config(first), None);
    }

    #[test]
    fn configured_mirror_offer_frame_throttles_and_carries_accumulated_damage() {
        let _capture = super::super::capture_test_lock();
        let (mut hub, screen, current) = hub_with_virtual(3, 160, 120);
        let caps = CAP_RAW565 | CAP_JPEG | wire::CAP_MIRROR_CONFIG;
        let (view, _, _) = hub
            .attach_with_mirror(
                Form::Mirror,
                screen,
                current,
                caps,
                Some(wire::MirrorConfig {
                    quality: 65,
                    max_fps: 10,
                }),
            )
            .expect("configured view");
        let pixels = alloc::vec![0x33u8; 160 * 120 * 2];
        hub.offer_frame(CapturedFrame {
            screen_id: screen,
            frame: &pixels,
            width: 160,
            height: 120,
            damage: iot_core::drivers::surface::FrameDamage::FULL,
            at_ms: 1_000,
        });
        let first = hub.take_outgoing(view).expect("first keyframe");
        assert!(hub.ack(view, first.seq));

        let mut small = iot_core::drivers::surface::FrameDamage::NONE;
        small.add(DamageRect::new(2, 3, 8, 8));
        hub.offer_frame(CapturedFrame {
            screen_id: screen,
            frame: &pixels,
            width: 160,
            height: 120,
            damage: small,
            at_ms: 1_050,
        });
        assert!(
            hub.take_outgoing(view).is_none(),
            "50 ms is throttled at 10 fps"
        );
        assert_eq!(hub.mirrors[0].encoded(), 1);

        hub.offer_frame(CapturedFrame {
            screen_id: screen,
            frame: &pixels,
            width: 160,
            height: 120,
            damage: small,
            at_ms: 1_100,
        });
        let patch = hub.take_outgoing(view).expect("patch after interval");
        assert_eq!(patch.kind, FrameKind::PatchRaw);
        assert!(patch.payload.starts_with(b"MRW1"));
        hub.detach(view);
    }

    #[test]
    fn mirror_without_views_costs_no_encode() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let pixels = alloc::vec![0u8; 32 * 32 * 2];
        hub.offer_frame(frame(0, 32, 32, &pixels));
        assert!(hub.mirrors.is_empty());
        assert!(!capture::wanted(0));
    }

    #[test]
    fn raw_patches_for_small_damage_and_fallback_when_encode_fails() {
        let _capture = super::super::capture_test_lock();
        let (mut hub, screen, current) = hub_with_virtual(2, 160, 120);
        let (view, _, _) = hub
            .attach(Form::Mirror, screen, current, CAP_RAW565 | CAP_JPEG)
            .expect("view");
        let pixels = alloc::vec![0x55u8; 160 * 120 * 2];
        // First frame is always a keyframe; ACK it before a small patch.
        hub.offer_frame(frame(screen, 160, 120, &pixels));
        let first = hub.take_outgoing(view).expect("first keyframe");
        assert_eq!(first.kind, FrameKind::Keyframe);
        assert!(hub.ack(view, first.seq));

        let mut small = iot_core::drivers::surface::FrameDamage::NONE;
        small.add(DamageRect::new(0, 0, 8, 8));
        hub.offer_frame(CapturedFrame {
            screen_id: screen,
            frame: &pixels,
            width: 160,
            height: 120,
            damage: small,
            at_ms: 10,
        });
        let out = hub.take_outgoing(view).expect("patch");
        assert_eq!(out.kind, FrameKind::PatchRaw);
        assert!(out.payload.starts_with(b"MRW1"));
        assert!(hub.ack(view, out.seq));

        // A too-small frame cannot encode: no frame queued and no panic.
        hub.offer_frame(frame(screen, 160, 120, &[0; 8]));
        assert!(hub.take_outgoing(view).is_none());
        hub.detach(view);
    }

    #[test]
    fn page_change_advances_generations_and_stale_pointer_reports_current() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        let (view, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("view");
        let down = |seq| PointerInput {
            id: 2,
            seq,
            x: 5,
            y: 5,
            phase: PointerPhase::Down,
        };
        hub.pointer(view, current, down(1)).expect("down");
        assert!(hub.next_remote().is_some());
        let mut topology = hub.topology;
        topology.touch_state();
        topology.touch_layouts();
        hub.sync_topology(topology);
        let moved = hub.current_generations_for_view(view).expect("view alive");
        assert_ne!(moved.state_epoch, current.state_epoch);
        assert_ne!(moved.layout_gen, current.layout_gen);
        assert_eq!(hub.pointer(view, current, down(2)), Err(InputError::Stale));
        hub.pointer(view, moved, down(2)).expect("resynced press");
        let remote = hub.next_remote().expect("remote input");
        assert_eq!(remote.layout_gen, moved.layout_gen);
        assert_eq!(remote.state_epoch, moved.state_epoch);
        hub.detach(view);
    }

    #[test]
    fn held_pointer_and_button_survive_state_epoch_but_not_layout_changes() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        hub.set_buttons(alloc::vec![ButtonInfo {
            id: 0,
            label: "Boot",
        }]);
        let current = gens(&hub, 0);
        let (view, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("view");
        let pointer = |id, seq, phase| PointerInput {
            id,
            seq,
            x: 5,
            y: 5,
            phase,
        };
        let button = |seq, phase| ButtonInput { id: 0, seq, phase };
        hub.pointer(view, current, pointer(2, 1, PointerPhase::Down))
            .expect("pointer down");
        hub.button(view, current, button(2, ButtonPhase::Down))
            .expect("button down");

        let mut topology = hub.topology;
        topology.touch_state();
        hub.sync_topology(topology);
        let moved = hub.current_generations_for_view(view).expect("view alive");
        assert_ne!(moved.state_epoch, current.state_epoch);
        hub.pointer(view, current, pointer(2, 3, PointerPhase::Move))
            .expect("held pointer continues across its own state update");
        hub.button(view, current, button(4, ButtonPhase::Up))
            .expect("held button lifts across its own state update");
        assert_eq!(
            hub.pointer(view, current, pointer(3, 5, PointerPhase::Down)),
            Err(InputError::Stale),
            "a new pointer contact still needs the current epoch"
        );
        assert_eq!(
            hub.button(view, current, button(6, ButtonPhase::Down)),
            Err(InputError::Stale),
            "a new button press still needs the current epoch"
        );

        let mut topology = hub.topology;
        topology.touch_layouts();
        hub.sync_topology(topology);
        let current = hub.current_generations_for_view(view).expect("view alive");
        assert_ne!(current.layout_gen, moved.layout_gen);
        assert_eq!(
            hub.pointer(view, current, pointer(2, 7, PointerPhase::Move)),
            Err(InputError::Stale),
            "a layout change drops the held contact even with fresh generations"
        );
        assert_eq!(
            hub.button(view, current, button(8, ButtonPhase::Up)),
            Err(InputError::Stale),
            "a layout change drops held buttons too"
        );
        hub.detach(view);
    }

    #[test]
    fn shared_controller_lease_transfers_and_cancels_the_previous_held_contact() {
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        let (first, _, _) = hub
            .attach(Form::Scene, 0, current, CAP_SCENE)
            .expect("first");
        let (second, _, _) = hub
            .attach(Form::Scene, 0, current, CAP_SCENE)
            .expect("second");
        let input = |id: u8, seq: u32, phase: PointerPhase| PointerInput {
            id,
            seq,
            x: 10,
            y: 20,
            phase,
        };
        assert_eq!(hub.controller_lease(), None);
        hub.pointer(first, current, input(3, 1, PointerPhase::Down))
            .expect("first controls");
        assert_eq!(hub.controller_lease(), Some(first));
        assert!(hub.next_remote().is_some());
        assert_eq!(
            hub.pointer(first, current, input(3, 1, PointerPhase::Move)),
            Err(InputError::Stale),
            "repeated input sequence is dropped"
        );
        let mut stale = current;
        stale.viewport_gen += 1;
        assert_eq!(
            hub.pointer(second, stale, input(4, 1, PointerPhase::Down)),
            Err(InputError::Stale)
        );
        assert_eq!(
            hub.controller_lease(),
            Some(first),
            "stale input never claims"
        );
        hub.pointer(second, current, input(4, 1, PointerPhase::Down))
            .expect("second takes over");
        assert_eq!(hub.controller_lease(), Some(second));
        assert!(
            hub.take_remote_cancel(),
            "takeover releases remote contacts"
        );
        assert!(hub.next_remote().is_some(), "new down is still queued");
        hub.detach(second);
        assert_eq!(
            hub.controller_lease(),
            None,
            "last holder detach releases lease"
        );
        hub.detach(first);
        assert!(!hub.views.iter().any(|state| state.id == first));
    }

    #[test]
    fn scene_attach_requires_scene_capability() {
        use crate::shared::snapshot::FrameSnapshot;
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        assert_eq!(
            hub.attach(Form::Scene, 0, current, 0),
            Err(AttachError::Capability)
        );
        assert_eq!(
            hub.attach(Form::Scene, 0, current, 8),
            Err(AttachError::Capability),
            "a fallback-only client cannot attach the shared renderer"
        );
        let (view, _, caps) = hub
            .attach(Form::Scene, 0, current, super::super::scene::DEVICE_CAPS)
            .expect("scene");
        assert_eq!(caps, super::super::scene::DEVICE_CAPS);
        assert!(hub.take_snapshot_request(0));
        assert!(!hub.take_snapshot_request(0));
        hub.offer_snapshot(0, &FrameSnapshot::default());
        #[cfg(feature = "page-model")]
        {
            let first = hub.take_outgoing(view).expect("baseline chunk");
            assert_eq!(first.kind, FrameKind::Baseline);
            assert!(hub.ack(view, first.seq));
            while let Some(next) = hub.take_outgoing(view) {
                assert!(hub.ack(view, next.seq));
            }
        }
        hub.detach(view);
    }

    #[cfg(feature = "page-model")]
    #[test]
    fn scene_detach_releases_baseline_and_reconnect_requests_a_fresh_one() {
        use crate::shared::route::PageId;
        use crate::shared::snapshot::FrameSnapshot;
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        let (view, _, _) = hub
            .attach(Form::Scene, 0, current, super::super::scene::DEVICE_CAPS)
            .expect("scene");
        assert!(hub.take_snapshot_request(0));
        let frame = FrameSnapshot {
            page: PageId::Menu,
            ..Default::default()
        };
        hub.offer_snapshot(0, &frame);
        while let Some(chunk) = hub.take_outgoing(view) {
            assert!(hub.ack(view, chunk.seq));
        }
        assert!(hub.scenes[0].has_baseline());

        hub.detach(view);
        assert!(!hub.scenes[0].has_baseline());
        assert_eq!(hub.scenes[0].cached_resources(), 0);
        assert_eq!(hub.scenes[0].cached_bytes(), 0);

        let (reconnect, _, _) = hub
            .attach(Form::Scene, 0, current, super::super::scene::DEVICE_CAPS)
            .expect("reconnect");
        assert!(
            hub.take_snapshot_request(0),
            "a reconnected view asks for the released baseline again"
        );
        hub.offer_snapshot(0, &frame);
        let first = hub.take_outgoing(reconnect).expect("fresh baseline");
        assert_eq!(first.kind, FrameKind::Baseline);
        hub.detach(reconnect);
    }

    #[test]
    fn outbox_is_bounded_per_view_and_topology_changes_cancel_remote_contacts() {
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        {
            let (view, _, _) = hub
                .attach(Form::Scene, 0, current, CAP_SCENE)
                .expect("view");
            for seq in 0..(MAX_OUTBOX as u32 + 4) {
                Hub::push(
                    &mut hub.views[0],
                    Outgoing {
                        kind: FrameKind::Baseline,
                        seq: seq as u16,
                        generations: current,
                        payload: Payload::from_vec(alloc::vec![seq as u8]),
                    },
                );
            }
            assert_eq!(hub.views[0].queue.len(), MAX_OUTBOX);
            let front = hub.views[0].queue.front().expect("bounded queue");
            assert_eq!(front.seq, 4, "oldest frames dropped first");
            hub.pending_remote.push_back(RemoteInput::new(
                0,
                current.topology_gen,
                current.viewport_gen,
                current.layout_gen,
                current.state_epoch,
                1,
                iot_core::drivers::input::TouchEvent {
                    points: [TouchPoint {
                        id: 1,
                        x: 1,
                        y: 1,
                        status: TouchStatus::Down,
                    }; MAX_TOUCH_POINTS],
                    len: 1,
                },
            ));
            let mut topology = hub.topology;
            topology
                .add_virtual(400, 300, ScreenRect::new(320, 0, 400, 300))
                .expect("virtual");
            hub.sync_topology(topology);
            assert!(hub.next_remote().is_none());
            assert!(hub.take_remote_cancel());
            // Screen 0 remains, view stays attached but gets a fresh generation.
            assert!(!hub.view_detached(view));
            let moved = gens(&hub, 0);
            assert_eq!(moved.topology_gen, current.topology_gen + 1);
            hub.detach(view);
        }
    }

    #[test]
    fn removing_a_screen_detaches_its_views_and_drops_screen_state() {
        let mut hub = Hub::new();
        let mut topology = Topology::new();
        let virtual_id = topology
            .add_virtual(400, 300, ScreenRect::new(320, 0, 400, 300))
            .expect("virtual");
        hub.sync_topology(topology);
        let current = gens(&hub, virtual_id);
        let (view, _, _) = hub
            .attach(Form::Scene, virtual_id, current, CAP_SCENE)
            .expect("view");
        topology.remove(virtual_id);
        hub.sync_topology(topology);
        assert!(hub.view_detached(view));
        assert!(hub.scenes.is_empty());
        assert!(hub.take_remote_cancel());
        hub.detach(view);
        assert!(hub.view_detached(view), "already detached");
    }

    #[test]
    fn renegotiate_is_form_specific() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        let (mirror, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_JPEG)
            .expect("mirror");
        assert!(hub.accepts_generations(mirror, current));
        let mut stale = current;
        stale.state_epoch += 1;
        assert!(!hub.accepts_generations(mirror, stale));
        assert!(!hub.renegotiate(mirror, CAP_JPEG | CAP_RAW565));
        hub.detach(mirror);
    }

    #[test]
    fn mirror_timeout_retransmits_an_idle_inflight_keyframe() {
        let _capture = super::super::capture_test_lock();
        let (mut hub, screen, current) = hub_with_virtual(1, 160, 120);
        let (view, _, _) = hub
            .attach(Form::Mirror, screen, current, CAP_JPEG)
            .expect("view");
        let pixels = alloc::vec![0u8; 160 * 120 * 2];
        hub.offer_frame(frame(screen, 160, 120, &pixels));
        let first = hub.take_outgoing(view).expect("first keyframe");
        assert!(hub.timeout(view));
        let resend = hub
            .take_outgoing(view)
            .expect("timeout resends without new capture");
        assert_eq!(resend.kind, FrameKind::Keyframe);
        assert_ne!(resend.seq, first.seq);
        assert_eq!(resend.payload, first.payload);
        assert!(hub.ack(view, resend.seq));
        assert!(hub.take_outgoing(view).is_none());
        hub.detach(view);
    }

    #[test]
    fn remote_button_routing_checks_capability_generations_sequence_and_lease() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        hub.set_buttons(alloc::vec![ButtonInfo {
            id: 0,
            label: "Boot",
        }]);
        assert_eq!(
            hub.buttons(),
            alloc::vec![ButtonInfo {
                id: 0,
                label: "Boot",
            }]
        );
        let current = gens(&hub, 0);
        let (first, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("first");
        let (second, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("second");
        hub.button(
            first,
            current,
            ButtonInput {
                id: 0,
                seq: 1,
                phase: ButtonPhase::Down,
            },
        )
        .expect("down accepted");
        assert_eq!(hub.controller_lease(), Some(first));
        let down = hub.next_remote_button().expect("queued down");
        assert_eq!(down.screen_id, 0);
        assert_eq!(down.topology_gen, current.topology_gen);
        assert_eq!(down.viewport_gen, current.viewport_gen);
        assert_eq!(down.layout_gen, current.layout_gen);
        assert_eq!(down.state_epoch, current.state_epoch);
        assert_eq!((down.id, down.pressed), (0, true));
        assert_eq!(
            hub.button(
                first,
                current,
                ButtonInput {
                    id: 0,
                    seq: 1,
                    phase: ButtonPhase::Up,
                }
            ),
            Err(InputError::Stale),
            "the shared input sequence drops a replayed edge"
        );
        assert_eq!(
            hub.button(
                first,
                current,
                ButtonInput {
                    id: 4,
                    seq: 2,
                    phase: ButtonPhase::Down,
                }
            ),
            Err(InputError::BadRequest),
            "only buttons the board reported are accepted"
        );
        let mut stale = current;
        stale.layout_gen += 1;
        assert_eq!(
            hub.button(
                first,
                stale,
                ButtonInput {
                    id: 0,
                    seq: 2,
                    phase: ButtonPhase::Up,
                }
            ),
            Err(InputError::Stale)
        );
        hub.button(
            second,
            current,
            ButtonInput {
                id: 0,
                seq: 1,
                phase: ButtonPhase::Down,
            },
        )
        .expect("second takes the lease");
        assert!(
            hub.take_remote_cancel(),
            "lease transfer cancels previous hold"
        );
        assert_eq!(hub.controller_lease(), Some(second));
        let takeover = hub.next_remote_button().expect("new view down queued");
        assert_eq!(takeover.pressed, true);
        hub.button(
            second,
            current,
            ButtonInput {
                id: 0,
                seq: 2,
                phase: ButtonPhase::Up,
            },
        )
        .expect("up accepted");
        let up = hub.next_remote_button().expect("up queued");
        assert_eq!(up.pressed, false);

        hub.button(
            second,
            current,
            ButtonInput {
                id: 0,
                seq: 3,
                phase: ButtonPhase::Down,
            },
        )
        .expect("pending down before detach");
        hub.detach(second);
        assert!(
            hub.next_remote_button().is_none(),
            "detach drops queued buttons"
        );
        assert!(hub.take_remote_cancel());
        assert_eq!(
            hub.button(
                second,
                current,
                ButtonInput {
                    id: 0,
                    seq: 4,
                    phase: ButtonPhase::Up,
                }
            ),
            Err(InputError::Detached)
        );
        hub.detach(first);
    }
    #[test]
    fn remote_idle_is_reported_when_the_last_active_view_leaves_and_new_attach_cancels_it() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let current = gens(&hub, 0);
        let (first, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("first");
        let (second, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("second");
        assert!(!hub.take_remote_idle(), "fresh hub has no idle notice");

        hub.detach(first);
        assert!(!hub.take_remote_idle(), "one active view remains");
        hub.detach(second);
        assert!(hub.take_remote_idle(), "the last active view left");
        assert!(!hub.take_remote_idle(), "the notice is one-shot");

        let (third, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("third");
        hub.detach(third);
        assert!(hub.take_remote_idle());
        let (fourth, _, _) = hub
            .attach(Form::Mirror, 0, current, CAP_RAW565)
            .expect("fourth");
        assert!(
            !hub.take_remote_idle(),
            "a successful attach cancels the pending restore"
        );
        hub.detach(fourth);
        assert!(hub.take_remote_idle());
    }

    #[test]
    fn removing_the_last_active_views_screen_reports_remote_idle_once() {
        let _capture = super::super::capture_test_lock();
        let mut hub = Hub::new();
        let mut topology = Topology::new();
        let virtual_id = topology
            .add_virtual(400, 300, ScreenRect::new(320, 0, 400, 300))
            .expect("virtual");
        hub.sync_topology(topology);
        let current = gens(&hub, virtual_id);
        let (view, _, _) = hub
            .attach(Form::Scene, virtual_id, current, CAP_SCENE)
            .expect("view");
        topology.remove(virtual_id);
        hub.sync_topology(topology);
        assert!(hub.view_detached(view));
        assert!(hub.take_remote_idle());
        hub.detach(view);
        assert!(hub.view_detached(view), "already detached");
        assert!(
            !hub.take_remote_idle(),
            "cleaning up an already detached view does not repeat the notice"
        );
    }
}
