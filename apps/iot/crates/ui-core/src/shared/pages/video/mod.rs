//! The Video page: a local MJPEG frame filling the panel, with back and pause controls drawn
//! over it. The frame pixels come from the shared video slot, not the page tree.

pub use crate::drivers::input::{GestureEvent, InputEvent};
pub use crate::light::Rgb;
pub use crate::ui::{Children, Layout, Row, Style, Text, Ui};

pub use crate::shared::i18n::Msg;
pub use crate::shared::intent::{BusinessIntent, InputIntent, MediaIntent, NavigationIntent};
pub use crate::shared::model::{DeviceState, LocalMediaKind, LocalMediaPhase};
pub use crate::shared::page::Body;
pub use crate::shared::route::PageId;
pub use crate::shared::snapshot::{FrameSnapshot, PageContext};
pub use crate::shared::ui::foundation::theme::ButtonKind;
pub use crate::shared::ui::widgets::Button;

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Service};

/// The video page's return control; clear of widget and page tags.
pub const TAG_FILES: u16 = 970;
/// The pause/resume control.
pub const TAG_PAUSE: u16 = 980;

/// The Video page draws the shared local frame and its two touch controls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoPage;

impl Service for VideoPage {}

impl LocalPage for VideoPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        let tag = layout.hit(i32::from(x), i32::from(y))?.tag;
        match tag {
            TAG_FILES => Some(BusinessIntent::Navigation(NavigationIntent::Go(
                PageId::Files.code(),
            ))),
            TAG_PAUSE => {
                if state.local_media.kind != LocalMediaKind::Video || !state.local_media.is_busy() {
                    return None;
                }
                Some(BusinessIntent::Media(if state.local_media.paused {
                    MediaIntent::Resume
                } else {
                    MediaIntent::Pause
                }))
            }
            _ => None,
        }
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
            .with_ground(Some(Rgb(0, 0, 0)))
            .with_repaints(crate::shared::pages::layer::Repaint::PageOrOverlay)
    }
}

pub fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let media = snapshot.local_media;
    let t = move |msg: Msg| msg.bytes(lang);
    let status = match media.phase {
        LocalMediaPhase::Failed => Some(t(Msg::VideoFailed)),
        LocalMediaPhase::Loading => Some(t(Msg::VideoLoading)),
        _ if media.paused => Some(t(Msg::VideoPaused)),
        _ => None,
    };
    let pause = if media.paused {
        Msg::VideoResume
    } else {
        Msg::VideoPause
    };
    Body((Row::new(
        Style::new().between().gap(4),
        (
            Button::new(t(Msg::PageFiles))
                .kind(ButtonKind::Text)
                .tag(TAG_FILES),
            status.map(|text| Text::new(text, Style::new().nowrap())),
            Button::new(t(pause)).kind(ButtonKind::Text).tag(TAG_PAUSE),
        ),
    ),))
}
