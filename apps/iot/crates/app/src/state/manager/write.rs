//! Every write: an intent off the bus, a report from a worker, the clock's tick.
//!
//! Systems write, renderers read.

use super::DeviceManager;
use crate::services::files::{FilesFailure, FilesPageListing};
use crate::shared::intent::{BusinessIntent, InputIntent, Intent, LinkIntent, MediaIntent};
use crate::shared::model::{
    ButtonMark, Command, Dispatch, Effects, FilePath, LocalMediaKind, RecordingSummary, Report,
    TimeOfDay, TouchMark,
};
use crate::shared::text::TextPageData;
use iot_core::drivers::audio::AudioSample;
use iot_core::drivers::input::clicks;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::drivers::network::{ApList, Ipv4};
use iot_core::ui::Layout;

impl DeviceManager {
    /// Route one intent all the way to the state it moves, and answer with what the model cannot do
    /// itself. The two halves touch different fields — the write lands in `touch`/`motion`, the
    /// binding reads page, lights and link — and their order is a reading order, not a dependency.
    pub fn apply_intent(&mut self, intent: Intent, layout: &Layout) -> Option<Command> {
        let business = match intent {
            Intent::Input(op) => {
                self.apply_input(op);
                self.layout = *layout;
                self.services.on_input(&op, &self.state, &self.layout)?
            }
            Intent::Business(business) => {
                self.layout = *layout;
                business
            }
            Intent::Remote(business) => {
                self.layout = *layout;
                if let Some(mark) = business.remote_mark() {
                    self.state.status.mark_remote(mark);
                }
                business
            }
        };
        self.apply_business(business)
    }

    /// The input boundary from a test's seat: the call `apply_intent` makes, without the bus.
    #[cfg(all(test, feature = "localpage"))]
    pub(crate) fn translate(&mut self, op: &InputIntent) -> Option<BusinessIntent> {
        self.services.on_input(op, &self.state, &self.layout)
    }

    /// Route one input event to the record that owns it: motion to the part's tallies,
    /// everything the panel reports to the touch record.
    pub(crate) fn apply_input(&mut self, op: InputIntent) {
        match op.event {
            InputEvent::Button(event) => {
                self.state.status.mark_button(ButtonMark::of(event));
            }
            InputEvent::Motion(batch) => {
                if self.state.backed.motion.is_some() {
                    self.state.motion.apply(batch);
                }
            }
            InputEvent::Touch(event) => self.state.touch.on_frame(event),
            InputEvent::Gesture(gesture) => {
                if let Some(mark) = touch_mark(gesture) {
                    self.state.status.mark_touch(mark);
                }
                self.state.touch.on_gesture(gesture);
            }
            InputEvent::ChipGesture(id) => self.state.touch.view.chip_gesture_id = id,
        }
    }

    /// One business intent, one owner: the owner settles its record and says what the device
    /// still owes. The page turn and the demand stay here — they read the stack the owner just
    /// moved, which is the manager's to hold.
    pub(crate) fn apply_business(&mut self, intent: BusinessIntent) -> Option<Command> {
        if intent.is_action() {
            self.state.actions = self.state.actions.wrapping_add(1);
        }
        let leaving = self.state.page();
        let video_on_screen = leaving == crate::state::PageId::Video
            && self.state.local_media.kind == LocalMediaKind::Video
            && self.state.local_media.is_busy();
        let (command, effects) = self.services.apply(&intent, &mut self.state);
        if video_on_screen
            && self.state.page() == crate::state::PageId::Video
            && !(self.state.local_media.kind == LocalMediaKind::Video
                && self.state.local_media.is_busy())
        {
            self.state.nav.go(
                crate::state::PageId::Files,
                self.state.backed,
                self.state.surface_roles,
            );
        }
        self.services
            .files_sync_playing(self.state.recording.playing);
        self.services
            .files_sync_media(self.active_local_media_path());
        self.apply_effects(effects);
        let landed = self.state.page();
        if landed != leaving {
            self.services.leave(leaving);
            self.services.enter(landed);
            if landed == crate::state::PageId::System && self.state.backed.files {
                self.services.files_request_reload();
            }
        }
        let mut leaving_command = command;
        if landed != leaving
            && matches!(
                (leaving, self.state.local_media.kind),
                (crate::state::PageId::Text, LocalMediaKind::Text)
                    | (crate::state::PageId::Video, LocalMediaKind::Video)
            )
            && self.state.local_media.is_busy()
        {
            let (stop_command, stop_effects) = self
                .services
                .apply(&BusinessIntent::Media(MediaIntent::Stop), &mut self.state);
            if leaving_command.is_none() {
                leaving_command = stop_command;
            }
            self.services
                .files_sync_media(self.active_local_media_path());
            self.apply_effects(stop_effects);
        }
        let command = leaving_command;
        // Remote generations stay stable across worker reports whose updates paint no remote
        // frame; only actions and page changes advance the projection epoch.
        if intent.is_action() || landed != leaving {
            self.topology.touch_state();
        }
        if landed != leaving {
            self.topology.touch_layouts();
        }
        self.settle_demand();
        command
    }

    /// A scan round landed: the record keeps the list, and the page clamps its draft to it as
    /// any other link report.
    pub fn apply_scan(&mut self, list: ApList) {
        if !self.state.backed.network {
            return;
        }
        self.state.network.set_scan(list);
        let _ = self.apply_business(BusinessIntent::Link(LinkIntent::Scan));
    }

    /// An HTTP request landed: the record keeps the report in its row and frees the lane.
    pub fn apply_http(&mut self, lane: u8, report: Report) {
        self.state.http.land(lane, report);
    }

    /// The next request this frame may start.
    pub fn next_http(&mut self) -> Option<Dispatch> {
        self.state.http.dispatch()
    }

    /// Whether a stop is waiting to be broadcast to every lane.
    pub fn take_http_cancel(&mut self) -> bool {
        self.state.http.take_cancel()
    }

    /// DHCP answered: the gateway takes the first candidate row.
    pub fn apply_gateway(&mut self, gateway: Ipv4) {
        self.state.http.adopt_gateway(gateway.octets());
    }

    pub fn apply_capture(&mut self, sample: AudioSample, now_ms: u32) {
        self.state.audio.observe(sample, self.state.backed.audio);
        if self.state.backed.audio {
            self.state.status.note_mic(now_ms);
        }
    }

    /// The store's completed list, newest first, as the runtime reports it after a command.
    pub fn apply_recordings(&mut self, recordings: &[RecordingSummary]) {
        self.state.recording.set_summaries(recordings);
        self.services
            .files_sync_playing(self.state.recording.playing);
        self.services
            .files_sync_media(self.active_local_media_path());
        if self.state.page() == crate::state::PageId::Files {
            self.services.files_request_reload();
        }
    }

    pub(crate) fn files_listing_target(&self) -> Option<(FilePath, u16)> {
        self.services.files_listing_target()
    }

    pub(crate) fn take_files_reload(&mut self) -> Option<(FilePath, u16)> {
        self.services.files_take_reload()
    }

    pub(crate) fn apply_files_listing(&mut self, listing: FilesPageListing) {
        self.services.files_apply_listing(listing);
        self.services
            .files_sync_media(self.active_local_media_path());
    }

    pub(crate) fn apply_files_failure(&mut self, failure: FilesFailure) {
        self.services.files_apply_failure(failure);
    }

    pub(crate) fn sync_files_playing(&mut self, playing: Option<u8>) {
        self.services.files_sync_playing(playing);
        self.services
            .files_sync_media(self.active_local_media_path());
    }

    fn active_local_media_path(&self) -> Option<FilePath> {
        self.state
            .local_media
            .is_busy()
            .then_some(self.state.local_media.path)
    }

    pub(crate) fn apply_text_page(&mut self, data: &TextPageData) {
        if data.file {
            self.services.text_load(data);
        } else {
            self.services.text_clear();
        }
        self.topology.touch_state();
        self.topology.touch_layouts();
    }

    pub(crate) fn take_text_next(&mut self) -> bool {
        self.services.text_next_requested()
    }

    /// The store refused to open a slot; the page may ask again.
    pub fn recording_start_failed(&mut self) {
        self.recording_stopped();
    }

    /// The store stopped without a browser stop (for example, its slot filled).
    pub fn recording_stopped(&mut self) {
        self.state.recording.active = false;
    }

    /// The saved recording reached its end on the fail-free path; clear the play latch.
    pub fn recording_playback_finished(&mut self) {
        self.state.recording.playing = None;
        self.services.files_sync_playing(None);
    }

    pub fn tick_notice(&mut self, now_ms: u32) {
        self.state.notice = self.state.notice.and_then(|notice| notice.tick(now_ms));
    }

    pub fn tick_status(&mut self, now_ms: u32) {
        self.state.status.tick(now_ms);
        self.state.uptime_secs = now_ms / 1_000;
    }

    /// Installs a wall time stamped at `now_ms`; the RTC source shares this entry.
    pub fn apply_wall_time(&mut self, now_ms: u32, time: TimeOfDay) {
        self.state.status.set_wall(now_ms, time);
    }

    /// What a domain asked the rest of the device for, applied after its own state settled.
    fn apply_effects(&mut self, effects: Effects) {
        if let Some(sound) = effects.sound {
            self.state.playback.start(sound, self.state.backed.playback);
        }
        if let Some(kind) = effects.notice {
            self.state.announce(kind);
        }
        if let Some((pattern, window_ms)) = effects.clicks {
            clicks().set(pattern, window_ms);
        }
        if let Some(mark) = effects.link_notice
            && self.state.backed.network
        {
            self.state.status.mark_link(mark);
        }
        if let Some(time) = effects.wall_time {
            self.state.status.arm_wall(time);
        }
    }
}

fn touch_mark(gesture: GestureEvent) -> Option<TouchMark> {
    match gesture {
        GestureEvent::Tap { .. } => Some(TouchMark::Tap),
        GestureEvent::LongPress { .. } => Some(TouchMark::Hold),
        GestureEvent::Swipe { direction, .. } => Some(TouchMark::Swipe(direction)),
        GestureEvent::Press { .. } | GestureEvent::Drag { .. } | GestureEvent::Ghost => None,
    }
}
