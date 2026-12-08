//! One chain, five words: `Event` → `Intent` → `Action` → `State` (RAM) → `Hardware`. An action
//! only writes state; hardware only reads it. The Network key grid lives in `keyboard`.

pub mod ime;
mod keyboard;

pub use self::keyboard::{CHARS, Cycling, Key, Layer, MAX_CANDIDATES, MULTITAP_WINDOW_MS};

/// The clipboard's bytes: one line of the Text page, sized to keep the intent ring inside the
/// audio capture window.
pub const CLIP_BYTES: usize = 192;

use crate::shared::i18n::Lang;
use crate::shared::ui::foundation::tag::Tag;
use iot_core::drivers::http::Url;
use iot_core::drivers::input::{ClickPattern, GestureEvent, InputEvent, SwipeDirection};
use iot_core::drivers::network::{AccessPoint, LinkStatus, Ssid};
use iot_core::ui::{Rect, ThemeId};

/// The page's question, kept with the business vocabulary because the answer is an intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Leave,
    Forget(AccessPoint),
}

impl Confirm {
    /// The network this question is about: the row the page highlights behind it.
    pub fn network(&self, link: LinkStatus) -> Option<AccessPoint> {
        match self {
            Confirm::Leave => link.ap,
            Confirm::Forget(ap) => Some(*ap),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputIntent {
    /// Wiring-order source that raised the event.
    pub source: u8,
    /// The input signal, verbatim from the driver.
    pub event: InputEvent,
}

impl InputIntent {
    /// A button carries its wiring order; a touch is the panel's own surface.
    pub const fn surface(&self) -> u8 {
        match self.event {
            InputEvent::Button(_) => self.source,
            _ => 0,
        }
    }

    /// The finger this event carries, when it carries one.
    pub const fn id(&self) -> Option<u8> {
        match self.event {
            InputEvent::Gesture(
                GestureEvent::Press { id, .. }
                | GestureEvent::Drag { id, .. }
                | GestureEvent::Tap { id, .. }
                | GestureEvent::Swipe { id, .. }
                | GestureEvent::LongPress { id, .. },
            ) => Some(id),
            _ => None,
        }
    }
}

/// What the device must act on, grouped by the record it writes; each owner matches its group
/// exhaustively, so a new variant cannot be left unanswered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusinessIntent {
    /// Where the device goes: the boot splash, the page cycle, the setup request.
    Navigation(NavigationIntent),
    /// What the radio reports. Written by the worker, never by a finger.
    Link(LinkIntent),
    /// What a finger asks of the network record: the draft, the list, the box.
    Network(NetworkIntent),
    /// What the HTTP test page asks the worker to fetch.
    Http(HttpIntent),
    Audio(AudioIntent),
    Playback(PlaybackAction),
    /// What a finger asks of the Menu's button grid.
    Menu(MenuIntent),
    /// What a finger asks of the device's own record rather than of a page.
    Settings(SettingsIntent),
    /// What a page's text field puts on the device's one clipboard.
    Clipboard(ClipboardIntent),
    /// What a finger asks of the lighting page: its scope, or one of its sliders.
    Lighting(LightingIntent),
    /// One light surface and the verb it is asked for; the instance is routing, not part of the verb.
    Light {
        instance: u8,
        action: LightAction,
    },
}

/// The device's own transitions: the splash ends, a hold asks for setup, the button turns the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationIntent {
    NextPage,
    /// A destination the user picked, by the route table's wire code: this layer names what
    /// is asked, not which page answers.
    Go(u8),
    SplashOver,
    RequestSetup,
}

/// What the panel's fingers ask of the network record: the draft, the list, the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkIntent {
    NoCopy(Ssid),
    Key { key: Key, at_ms: u32 },
    Choose(AccessPoint),
    AskForget(AccessPoint),
    Scroll { rows: i8 },
    Leave,
    Answer(Confirm),
    CloseSetup,
    SwitchHost,
    ScanNow,
    SetOpenAccessPoint(bool),
    Dismiss,
}

/// What the HTTP test page asks the worker to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpIntent {
    /// Fetch this URL once.
    Get(Url),
    /// Keep this URL as a candidate.
    Add(Url),
    /// Drop this URL from the candidates.
    Remove(Url),
    /// Request every candidate in order.
    CheckAll,
    /// Stop the run after the request in flight.
    Stop,
}

/// What the radio reports, and nothing the page decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkIntent {
    Status(LinkStatus),
    Mac([u8; 6]),
    /// A scan round landed; the record already holds the list, so this is only the notice.
    Scan,
}

/// The Audio page's one transition: start a recording, or stop and keep what it captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioIntent {
    Start,
    Stop,
}

/// What the Menu's grid asks of its one scroll region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuIntent {
    /// The user picked a page, named by the route table's wire code.
    Choose { page: u8 },
}

/// What a settings control asks of the device's own record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsIntent {
    /// The panel's words from now on; a build names the one it starts in.
    SetLang { lang: Lang },
    /// The panel's palette from now on; a build names the one it starts in.
    SetTheme { theme: ThemeId },
    /// How many presses a button may fold into one gesture, and how long it waits to decide.
    SetClicks {
        pattern: ClickPattern,
        window_ms: u16,
    },
}

/// What a text field puts on the clipboard. The bytes travel in the intent because the page
/// that copied them cannot write the device's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardIntent {
    Copy { bytes: [u8; CLIP_BYTES], len: u16 },
}

/// The copy intent for `selected`, truncated to what the device record holds. A read-only
/// block and a field both hand bytes over this way, so neither writes its own buffer copy.
pub fn copy_intent(selected: &[u8]) -> BusinessIntent {
    let mut bytes = [0u8; CLIP_BYTES];
    let len = selected.len().min(CLIP_BYTES);
    bytes[..len].copy_from_slice(&selected[..len]);
    BusinessIntent::Clipboard(ClipboardIntent::Copy {
        bytes,
        len: len as u16,
    })
}

/// One control on the lighting page. The discriminant is the wire tag, so the view, the hit
/// test and the handler cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum LightingControl {
    Off = 1,
    Page,
    All,
    Period,
    Hue,
    Peak,
    Backlight,
    PatternBreath,
    PatternSteady,
    PatternCycle,
    PatternAurora,
    PatternCandle,
    PatternPulse,
    PatternHeartbeat,
    PatternLightning,
    PatternSparkle,
    PatternStrobe,
    PatternPolice,
    PatternSos,
}

impl Tag for LightingControl {
    const ALL: &'static [Self] = &[
        Self::Off,
        Self::Page,
        Self::All,
        Self::Period,
        Self::Hue,
        Self::Peak,
        Self::Backlight,
        Self::PatternBreath,
        Self::PatternSteady,
        Self::PatternCycle,
        Self::PatternAurora,
        Self::PatternCandle,
        Self::PatternPulse,
        Self::PatternHeartbeat,
        Self::PatternLightning,
        Self::PatternSparkle,
        Self::PatternStrobe,
        Self::PatternPolice,
        Self::PatternSos,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

impl LightingControl {
    /// Whether the control is a slider rather than a cell of the scope strip.
    pub const fn slider(self) -> bool {
        matches!(
            self,
            Self::Period | Self::Hue | Self::Peak | Self::Backlight
        )
    }
}

/// What a finger asks of the lighting page: a press, the slide that follows it, or the lift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightingIntent {
    Press {
        id: u8,
        control: LightingControl,
    },
    /// The finger moved along the control's track: `pct` is the travel it covers, resolved
    /// against the box the page drew, so the write needs no geometry.
    Slide {
        control: LightingControl,
        pct: u8,
    },
    /// The finger landed somewhere on the control's track, with the same travel.
    Tap {
        control: LightingControl,
        pct: u8,
    },
    /// The finger left the glass: whatever it held is no longer held.
    LetGo,
}

/// A gesture the page has already resolved against its own tags and scroll box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureIntent {
    /// A contact landed; `tag` is the control under it, zero for bare canvas, and `value` is
    /// the cell inside a family, as on [`Self::Tap`].
    Press {
        id: u8,
        tag: u16,
        value: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// A press that outlived the long-press threshold without moving: `rect` is the control's
    /// box and `x`/`y` the point it held, so a page can select under the finger without a
    /// measured layout.
    Hold {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// The lift landed on the same control. `value` is the cell inside a family — a table row,
    /// a chart column, a calendar day — and zero for a control that is only itself. `rect` is
    /// the control's box, so a page reading an anchor needs no measured layout.
    Tap {
        id: u8,
        tag: u16,
        value: u16,
        rect: Rect,
    },
    /// A key of the field's keyboard; `tag` is the keyboard's own slot.
    Key { tag: u16, key: Key, at_ms: u32 },
    /// One cell of the page's own keypad, `0..12`.
    Pad { tag: u16, cell: u8 },
    /// A horizontal drag over a slide control: `dx` is travel from where the finger landed and
    /// `x` where it is now, so a page reading an absolute position needs no press sample.
    Slide {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
        rect: Rect,
    },
    /// The slide's lift, with its total travel: the page snaps to the card that travel picks.
    SlideEnd {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
        rect: Rect,
    },
    /// A two-dimensional drag over a canvas that reads both axes: the picker's square and strip.
    /// `rect` is the control's box in the frame the finger touched, so `apply` needs no layout.
    Point {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// A vertical drag on one wheel column; `y` is panel space and `rect` the wheel's box.
    Wheel {
        id: u8,
        tag: u16,
        column: u8,
        y: i16,
        at_ms: u32,
        rect: Rect,
    },
    /// The wheel's lift: a tap on a row when nothing moved, otherwise the fling.
    WheelEnd {
        id: u8,
        tag: u16,
        y: i16,
        at_ms: u32,
        rect: Rect,
    },
    /// The page moving something of its own on this finger: `tag` names the control.
    Drag {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        at_ms: u32,
        rect: Rect,
    },
}

/// The lamp's verbs; `Cycle` and `TogglePower` are the ones that can leave `Off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightAction {
    /// Off → breath → solid → off.
    Cycle,
    /// The next colour: the palette in solid, the hue group in breath.
    NextColor { forward: bool },
    /// The next step of the mode's own scalar: breath period, or solid brightness.
    Step,
    /// Shift the breathing envelope, or step solid brightness.
    Brightness { up: bool },
    /// The next time-based effect; solid mode enters breathing on its default effect.
    NextEffect,
    /// Off ↔ the last lit state's boot default.
    TogglePower,
}

impl LightAction {
    /// The step a resolved swipe asks for. A diagonal has no axis, so it asks for nothing.
    pub const fn from_swipe(direction: SwipeDirection) -> Option<Self> {
        match direction {
            SwipeDirection::Left => Some(Self::NextColor { forward: false }),
            SwipeDirection::Right => Some(Self::NextColor { forward: true }),
            SwipeDirection::Up => Some(Self::Brightness { up: true }),
            SwipeDirection::Down => Some(Self::Brightness { up: false }),
            SwipeDirection::UpLeft
            | SwipeDirection::UpRight
            | SwipeDirection::DownLeft
            | SwipeDirection::DownRight => None,
        }
    }
}

/// The output's trigger table: the page asks with `Next`/`SetMuted`, the worker answers with
/// `Finished`/`Started`/`Ready`/`Refused`. A tap while the part is down is the recovery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackAction {
    Next,
    SetMuted(bool),
    Finished,
    /// The worker started the sound the page asked for.
    Started,
    /// The worker found the output answering, with no sound involved.
    Ready,
    /// The worker could not carry out the request; the board's own words say why.
    Refused(&'static str),
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Input(InputIntent),
    Business(BusinessIntent),
}

/// Stateless recognition: fold a raw input event and its source into an input intent.
pub fn recognize(event: InputEvent, source: u8) -> InputIntent {
    InputIntent { source, event }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::drivers::input::{ButtonEvent, GestureEvent};

    #[test]
    fn the_lighting_tags_are_dense_and_read_back() {
        for (index, control) in LightingControl::ALL.iter().enumerate() {
            assert_eq!(control.tag(), index as u16 + 1);
            assert_eq!(LightingControl::from_tag(control.tag()), Some(*control));
        }
        assert_eq!(LightingControl::from_tag(0), None);
        assert_eq!(
            LightingControl::from_tag(LightingControl::ALL.len() as u16 + 1),
            None
        );
    }

    #[test]
    fn only_the_three_breath_rows_and_the_backlight_slide() {
        for control in LightingControl::ALL {
            assert_eq!(
                control.slider(),
                matches!(
                    control,
                    LightingControl::Period
                        | LightingControl::Hue
                        | LightingControl::Peak
                        | LightingControl::Backlight
                ),
                "{control:?}"
            );
        }
    }

    #[test]
    fn one_intent_stays_one_stack_word() {
        assert!(
            core::mem::size_of::<GestureIntent>() <= 32,
            "{} bytes",
            core::mem::size_of::<GestureIntent>()
        );
    }

    #[test]
    fn wraps_event_and_source() {
        let event = InputEvent::Button(ButtonEvent::Click);
        let intent = recognize(event, 3);
        assert_eq!(intent.source, 3);
        assert_eq!(intent.event, event);
    }

    #[test]
    fn carries_swipe_fields_verbatim() {
        let event = InputEvent::Gesture(GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Up,
            x: 10,
            y: 20,
            end_x: 10,
            end_y: 5,
            held_ms: 75,
            distance_px: 99,
            at_ms: 75,
        });
        let intent = recognize(event, 0);
        assert_eq!(intent.source, 0);
        assert_eq!(
            intent.event, event,
            "recognition keeps the gesture's tracking fields byte-for-byte"
        );
    }
}
