//! The camera feed owned by this screen, drawing from the sensor's own frame ring.

use alloc::boxed::Box;
use core::any::Any;

use esp_hal::time::Instant;
use iot_core::demand::CAMERA_THUMBNAIL_PERIOD_MS;
use iot_core::drivers::camera::{
    CameraSnapshot, CameraTarget, CapturePass, FrameAdvance, FrameSource,
};
use iot_core::drivers::media;
use iot_core::drivers::surface::ScreenPainter;

use crate::stack::note_stack_high_water;

use super::*;

const THUMBNAIL_INTERVAL_MS: u64 = CAMERA_THUMBNAIL_PERIOD_MS as u64;
/// How long a stream capture may hold the clock open for one frame. A sensor that is not
/// answering must not keep the interference on: the page retries on the next due tick.
const CAPTURE_BUDGET_MS: u64 = 1_000;
/// A failed capture waits this long before waking the sensor again, independent of the stream budget.
const RETRY_AFTER_MS: u64 = 250;

pub(super) struct CameraFeed {
    source: Option<Box<dyn FrameSource + Send>>,
    thumbnail_last_ms: Option<u64>,
    ledger: media::StreamLedger,
    retry_after_ms: Option<u64>,
    announced: bool,
    /// A stream capture has the clock open and is waiting for the sensor's frame.
    capturing: bool,
    capture_since_ms: u64,
    /// Real time. The pacer's frame clock skips the steps a late pass missed, and a sensor
    /// timeout or the stream's pace must not inherit that jump.
    started: Instant,
}

impl CameraFeed {
    pub(super) fn new() -> Self {
        Self {
            source: None,
            thumbnail_last_ms: None,
            ledger: media::StreamLedger::new(),
            retry_after_ms: None,
            announced: false,
            capturing: false,
            capture_since_ms: 0,
            started: Instant::now(),
        }
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis()
    }

    pub(super) fn attach(&mut self, camera: Box<dyn FrameSource + Send>) {
        self.source = Some(camera);
    }

    pub(super) fn pause(&mut self) {
        if let Some(source) = self.source.as_mut() {
            source.pause();
        }
    }

    pub(super) fn frame(&self) -> Option<iot_core::drivers::camera::CameraFrame<'_>> {
        self.source.as_ref()?.frame()
    }

    pub(super) fn resume(&mut self) -> bool {
        let Some(source) = self.source.as_mut() else {
            return false;
        };
        source.resume();
        true
    }

    /// One pass of the video stream: opens the clock only when a picture is due and the last
    /// one has left, encodes the first whole frame, and gates the clock again. Answers when the
    /// pass is done and the reading to paint; the sensor writes its own ring, never the panel
    /// strips, so no rows of the glass need restoring.
    pub(super) fn capture(&mut self) -> CapturePass {
        let now_ms = self.now_ms();
        let budget = media::device_budget(media::video_tier());
        let retry_ready = self.retry_after_ms.is_none_or(|at| now_ms >= at);
        let due = media::wanted() & media::WANT_VIDEO != 0
            && !media::camera().waiting()
            && retry_ready
            && self.ledger.admit(budget, now_ms);
        let Some(source) = self.source.as_mut() else {
            return CapturePass::Gated {
                readout: None,
                touched: false,
            };
        };
        if !self.capturing {
            if !due {
                source.gate();
                return CapturePass::Gated {
                    readout: None,
                    touched: false,
                };
            }
            source.wake();
            self.capturing = true;
            self.capture_since_ms = now_ms;
        }
        let advance = source.advance(now_ms);
        if advance != FrameAdvance::Fresh {
            if now_ms.saturating_sub(self.capture_since_ms) < CAPTURE_BUDGET_MS {
                return CapturePass::Running;
            }
            log::debug!(
                "[CAM] no frame in {} ms, clock gated",
                now_ms.saturating_sub(self.capture_since_ms)
            );
            source.gate();
            self.capturing = false;
            self.retry_after_ms = Some(now_ms.saturating_add(RETRY_AFTER_MS));
            return CapturePass::Gated {
                readout: None,
                touched: false,
            };
        }
        source.gate();
        self.capturing = false;
        let started = Instant::now();
        let waited = now_ms.saturating_sub(self.capture_since_ms);
        let output = media::camera_output();
        let mut encoded = 0;
        {
            let frame = source.frame();
            media::camera().publish_with_meta(
                ((output.width as u32) << 16) | output.height as u32,
                |out| {
                    let len = frame.and_then(|frame| {
                        media::encode_jpeg565_scaled(
                            frame.pixels,
                            frame.width,
                            frame.height,
                            output,
                            out,
                        )
                    });
                    encoded = len.unwrap_or(0);
                    len
                },
            );
        }
        let work_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let charged_at = self.started.elapsed().as_millis();
        if encoded == 0 {
            // Nothing was published, so the lane is released rather than left waiting.
            media::camera().delivered();
            self.ledger.charge(budget, 0, work_ms, charged_at);
            self.retry_after_ms = Some(charged_at.saturating_add(RETRY_AFTER_MS));
            log::debug!("[CAM] the frame did not encode");
        } else {
            let bytes = u32::try_from(encoded).unwrap_or(u32::MAX);
            self.ledger.charge(budget, bytes, work_ms, charged_at);
            if !self.announced {
                self.announced = true;
                log::info!(
                    "[CAM] streaming {}x{} {} jpegs quality {}, first {encoded} B in {} ms, \
                     clock gated between frames",
                    output.width,
                    output.height,
                    if output.gray { "gray" } else { "colour" },
                    output.quality,
                    waited + u64::from(work_ms)
                );
            }
        }
        CapturePass::Gated {
            readout: Some(CameraSnapshot {
                counters: source.counters(),
                geometry: source.geometry(),
                starting: false,
                fault: source.fault(),
            }),
            touched: false,
        }
    }

    /// The sensor's stored readings, without resuming or advancing it.
    pub(super) fn readout(&mut self) -> Option<CameraSnapshot> {
        let source = self.source.as_mut()?;
        Some(CameraSnapshot {
            counters: source.counters(),
            geometry: source.geometry(),
            starting: false,
            fault: source.fault(),
        })
    }

    pub(super) fn advance(&mut self, period_ms: u32) -> Option<CameraSnapshot> {
        let now_ms = self.now_ms();
        let source = self.source.as_mut()?;
        if self.capturing {
            // The lane closed with the clock still gated: hand the page back a preview path
            // that brings the part up again instead of polling a clock-less ring.
            self.capturing = false;
            source.pause();
            source.resume();
        }
        let advance = source.advance(now_ms);
        let fault = source.fault();
        if fault.is_none() && advance != FrameAdvance::Fresh {
            return None;
        }
        if period_ms >= CAMERA_THUMBNAIL_PERIOD_MS {
            let due = self
                .thumbnail_last_ms
                .is_none_or(|last| now_ms.saturating_sub(last) >= THUMBNAIL_INTERVAL_MS);
            if !due {
                return None;
            }
            self.thumbnail_last_ms = Some(now_ms);
        }
        Some(CameraSnapshot {
            counters: source.counters(),
            geometry: source.geometry(),
            starting: false,
            fault,
        })
    }
}

impl CameraTarget for Screen {
    fn paint_camera(
        &mut self,
        now_ms: u64,
        period_ms: u32,
        painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
    ) -> bool {
        Screen::paint_camera(self, now_ms, period_ms, painter, snapshot)
    }

    fn attach_camera(&mut self, camera: Box<dyn FrameSource + Send>) {
        self.camera.attach(camera);
    }

    fn release_camera(&mut self) {
        if self.owner.is_camera() {
            self.camera.pause();
            self.owner.released();
        }
    }
}

impl Screen {
    fn paint_camera(
        &mut self,
        _now_ms: u64,
        period_ms: u32,
        _painter: &mut dyn ScreenPainter,
        _snapshot: &dyn Any,
    ) -> bool {
        let path = media::CameraPaint::of(media::wanted());
        let readout = match path {
            media::CameraPaint::Stream { .. } => {
                // A session streams to the browser: the sensor's clock is the lane's to open, and
                // the glass keeps the page the user was on. The footer band still follows state
                // once the sensor is gated (records/iot/camera.md).
                let pass = self.camera.capture();
                if !self.owner.is_camera() {
                    self.owner.taken();
                }
                let Some((readout, touched)) = pass.footer_safe() else {
                    return false;
                };
                if !path.overlays_remote() || readout.is_none() {
                    self.pending = Some(Pending {
                        kind: PendingKind::CameraFooter {
                            overwritten: touched,
                        },
                        color: None,
                    });
                    return false;
                }
                if media::remote_pixels().is_none() {
                    self.pending = Some(Pending {
                        kind: PendingKind::CameraFooter {
                            overwritten: touched,
                        },
                        color: None,
                    });
                    return false;
                }
                readout
            }
            media::CameraPaint::RemoteOnly => {
                // The browser camera is the only source: leave the sensor gated and put the
                // buffer back if it was still owned.
                if self.owner.is_camera() {
                    self.camera.pause();
                    self.owner.released();
                }
                let readout = self.camera.readout();
                if readout.is_none() || media::remote_pixels().is_none() {
                    return false;
                }
                readout
            }
            media::CameraPaint::Preview => {
                if !self.owner.is_camera() {
                    if !self.camera.resume() {
                        return false;
                    }
                    self.owner.taken();
                }
                self.camera.advance(period_ms)
            }
        };
        let Some(readout) = readout else {
            return false;
        };
        let overlays_remote = path.overlays_remote();
        self.pending = Some(Pending {
            kind: PendingKind::CameraFrame {
                readout,
                overlays_remote,
            },
            color: None,
        });
        // Sampled here because the camera page reaches the panel through this path and nowhere
        // else: without it the reading is `0 B` for the whole run, which says nothing about the
        // stack. `repaint` covers the light pages and the audio page samples its own working set.
        note_stack_high_water();
        true
    }
}
