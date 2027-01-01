use crate::config::MotionConfig;
use crate::demand::{DemandKey, DemandKind};
pub use crate::diagnostics::{DeviceDiagnostics, HasDiagnostics};
use crate::drivers::audio::CaptureSink;
use crate::drivers::camera::FrameSource;
use crate::drivers::input::PollEntry;
use crate::drivers::motion::MotionCapabilities;
use crate::drivers::network::Station;
use crate::drivers::playback::Speaker;
use crate::drivers::recording::Recordings;
use crate::drivers::storage::Storage;
use crate::drivers::surface::WiredSurface;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// A hardware board instance.
pub trait Board: Sized {}

/// What the board wired, in one value. The page cycle and the boot-page clamp both ask this
/// rather than five positional bools that are one transposition away from a wrong page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Backed {
    /// `None` = no motion part on this board. `Some` = the part, carrying what it declares it
    /// can report — a part that reports nothing is still a part.
    pub motion: Option<MotionCapabilities>,
    pub audio: bool,
    pub playback: bool,
    pub camera: bool,
    pub network: bool,
    pub recording: bool,
    pub files: bool,
}

impl Backed {
    pub const NONE: Self = Self {
        motion: None,
        audio: false,
        playback: false,
        camera: false,
        network: false,
        recording: false,
        files: false,
    };

    /// What the motion part declares, and nothing at all when there is no part.
    pub const fn motion_caps(&self) -> MotionCapabilities {
        match self.motion {
            Some(caps) => caps,
            None => MotionCapabilities::EMPTY,
        }
    }

    /// The keys this wiring claims, `DISPLAY` first and then the device planes in the order
    /// [`DemandKind::ALL`] lists them. `playback` and `recording` own no key of their own, and
    /// the interaction path is not gated.
    pub fn demand_keys(&self) -> Vec<DemandKey> {
        core::iter::once(DemandKind::Display)
            .chain(
                DemandKind::ALL
                    .into_iter()
                    .filter(|kind| !matches!(kind, DemandKind::Display | DemandKind::Interaction)),
            )
            .map(DemandKey::of)
            .filter(|key| self.claims(*key))
            .collect()
    }

    /// Whether this board answers for `key`'s plane. Exhaustive over the kind, so a new
    /// demand kind cannot be added without saying what wiring backs it.
    pub fn claims(&self, key: DemandKey) -> bool {
        match key.kind() {
            DemandKind::Motion => self.motion.is_some(),
            DemandKind::Audio => self.audio,
            DemandKind::Camera => self.camera,
            DemandKind::Display => true,
            DemandKind::Interaction => false,
        }
    }
}

/// Board exposing the wired output surfaces, each carrying what it is for.
pub trait HasSurface: Board {
    fn take_surfaces(&mut self) -> Option<Vec<WiredSurface>>;
}

/// Board providing the input sources for the input pipeline.
pub trait HasInput: Board {
    fn take_input(&mut self) -> Option<Vec<PollEntry>>;
}

pub trait HasMotion: Board {
    fn take_motion(&mut self) -> Option<PollEntry>;

    fn motion_capabilities(&self) -> MotionCapabilities;

    fn motion_configurations(&self) -> &'static [MotionConfig] {
        &[]
    }
}

/// Board providing an audio capture source.
pub trait HasAudio: Board {
    fn take_audio(&mut self, sink: &'static dyn CaptureSink) -> Option<PollEntry>;
}

/// Board providing a camera.
pub trait HasCamera: Board {
    fn take_camera(&mut self) -> Option<Box<dyn FrameSource + Send>>;
}

/// Board providing a speaker.
pub trait HasPlayback: Board {
    type Speaker: Speaker + 'static;

    fn take_playback(&mut self) -> Option<Box<Self::Speaker>>;
}

/// Board providing the saved-recording partition.
pub trait HasRecording: Board {
    fn take_recordings(&mut self) -> Option<Box<dyn Recordings>>;
}

/// Board providing the removable or persistent filesystem the app works on.
pub trait HasStorage: Board {
    /// Whether the board exposes its filesystem to the file-management feature.
    fn supports_files(&self) -> bool {
        true
    }

    /// Always returns a storage object; a board without a medium answers
    /// [`crate::drivers::storage::StorageError::Unavailable`].
    fn take_storage(&mut self) -> Box<dyn Storage>;
}

/// Board providing a Wi-Fi station.
pub trait HasWifi: Board {
    type Station: Station + 'static;

    fn take_wifi(&mut self) -> Option<Box<Self::Station>>;
}

/// The part's own control surface, kept apart from the page's intent model.
pub trait DeviceControl: Sync {
    /// Restarts from a clean boot; a fault path has its own reset.
    fn reboot(&self);
}

/// Board owning the part's control surface.
pub trait HasControl: Board {
    fn take_control(&mut self) -> Box<dyn DeviceControl>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::camera::CameraTarget;
    use crate::drivers::input::{BUTTON_SCAN_MS, Button};
    use crate::drivers::playback::{Recovery, SampleSource, SpeakerFault, Tone};
    use crate::drivers::surface::{RgbLight, ScreenPainter, ScreenSurface, SurfaceRole};
    use crate::light::Rgb;
    use alloc::{boxed::Box, vec};
    use core::any::Any;

    struct FakeLight;

    impl RgbLight for FakeLight {
        fn set_rgb(&mut self, _color: Rgb) -> bool {
            true
        }
    }

    struct FakePage;

    impl RgbLight for FakePage {
        fn set_rgb(&mut self, _color: Rgb) -> bool {
            true
        }
    }

    impl CameraTarget for FakePage {
        fn paint_camera(
            &mut self,
            _now_ms: u64,
            _period_ms: u32,
            _painter: &mut dyn ScreenPainter,
            _snapshot: &dyn Any,
        ) -> bool {
            false
        }

        fn attach_camera(&mut self, _camera: Box<dyn FrameSource + Send>) {}
    }

    impl ScreenSurface for FakePage {
        fn repaint(
            &mut self,
            _painter: &mut dyn ScreenPainter,
            _snapshot: &dyn Any,
            _force: bool,
        ) -> bool {
            false
        }
    }

    struct FakeButton;

    impl Button for FakeButton {
        fn is_pressed(&self) -> bool {
            false
        }
    }

    struct FakeSpeaker;

    impl Speaker for FakeSpeaker {
        fn play(&mut self, _source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
            Ok(())
        }

        fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
            Ok(())
        }

        fn feed(&mut self, _now_ms: u64) -> bool {
            false
        }

        fn recover(&mut self) -> Option<Recovery> {
            None
        }
    }

    struct FakeBoard {
        lights: Option<Vec<WiredSurface>>,
        input: Option<Vec<PollEntry>>,
        playback: Option<FakeSpeaker>,
    }

    impl Board for FakeBoard {}

    impl HasSurface for FakeBoard {
        fn take_surfaces(&mut self) -> Option<Vec<WiredSurface>> {
            self.lights.take()
        }
    }

    impl HasInput for FakeBoard {
        fn take_input(&mut self) -> Option<Vec<PollEntry>> {
            self.input.take()
        }
    }

    impl HasPlayback for FakeBoard {
        type Speaker = FakeSpeaker;

        fn take_playback(&mut self) -> Option<Box<Self::Speaker>> {
            self.playback.take().map(Box::new)
        }
    }

    #[test]
    fn has_surface_delivers_every_surface_with_its_role_then_none() {
        let mut board = FakeBoard {
            lights: Some(vec![
                WiredSurface::Screen(Box::new(FakePage)),
                WiredSurface::Lamp(Box::new(FakeLight)),
            ]),
            input: None,
            playback: None,
        };
        let wired = board.take_surfaces().expect("surfaces present");
        assert_eq!(wired.len(), 2, "both surfaces in wiring order");
        assert_eq!(
            wired.iter().map(WiredSurface::role).collect::<Vec<_>>(),
            vec![SurfaceRole::Screen, SurfaceRole::Lamp],
            "each surface carries the role the board gave it"
        );
        let mut only = wired.into_iter();
        match only.next().unwrap() {
            WiredSurface::Screen(mut page) => {
                let _ = page.set_rgb(Rgb(1, 2, 3));
            }
            WiredSurface::Lamp(_) => panic!("the panel is wired first"),
        }
        match only.next().unwrap() {
            WiredSurface::Lamp(mut lamp) => {
                let _ = lamp.set_rgb(Rgb(3, 2, 1));
            }
            WiredSurface::Screen(_) => panic!("the lamp is wired second"),
        }
        assert!(board.take_surfaces().is_none(), "taken exactly once");
    }

    #[test]
    fn has_surface_delivers_a_single_surface_once() {
        let mut board = FakeBoard {
            lights: Some(vec![WiredSurface::Lamp(Box::new(FakeLight))]),
            input: None,
            playback: None,
        };
        let mut wired = board.take_surfaces().expect("surfaces present");
        assert_eq!(wired.len(), 1);
        assert_eq!(wired[0].role(), SurfaceRole::Lamp);
        match wired.pop().unwrap() {
            WiredSurface::Lamp(mut lamp) => {
                let _ = lamp.set_rgb(Rgb(1, 2, 3));
            }
            WiredSurface::Screen(_) => panic!("the only surface is a lamp"),
        }
        assert!(board.take_surfaces().is_none(), "taken exactly once");
    }

    #[test]
    fn has_input_delivers_sources_then_none() {
        let mut board = FakeBoard {
            lights: None,
            playback: None,
            input: Some(vec![PollEntry::button(0, FakeButton)]),
        };
        let sources = board.take_input().expect("input present");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].cadence_ms(), BUTTON_SCAN_MS);
        assert!(board.take_input().is_none(), "taken exactly once");
    }

    #[test]
    fn has_playback_delivers_a_speaker_once_or_not_at_all() {
        let mut unwired = FakeBoard {
            lights: None,
            input: None,
            playback: None,
        };
        assert!(unwired.take_playback().is_none());

        let mut wired = FakeBoard {
            lights: None,
            input: None,
            playback: Some(FakeSpeaker),
        };
        let mut speaker = wired.take_playback().expect("speaker present");
        speaker
            .play(Box::new(Tone::playing(vec![])))
            .expect("the fake codec answers");
        assert!(
            wired.take_playback().is_none(),
            "taken exactly once, so the app cannot start a second ring"
        );
    }
}
