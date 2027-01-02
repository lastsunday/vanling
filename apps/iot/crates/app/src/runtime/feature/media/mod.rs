//! The local media worker: one owner of the file session being read, decoded and played.
//! Storage I/O and decoding run in this cooperative task, never in the interrupt feed loop or
//! the render frame; every outcome returns to the state machine as a media intent.

pub mod codec;
pub mod reader;
pub mod sink;

use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};

use crate::runtime::feature::files::FilesHub;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::feature::storage::SharedStorage;
use crate::runtime::workers::Media;
use crate::shared::intent::{BusinessIntent, Intent, MediaIntent};
use crate::shared::model::{FilePath, LocalMediaError, LocalMediaKind, MediaCommand};

use self::codec::StoredCodec;
use self::reader::{MEDIA_CHUNK_BYTES, MediaReader};
use self::sink::{DeviceSink, MediaSink};

/// How long one cooperative step may spend before yielding and how long an active session
/// waits between steps. Music decode needs the 1 ms poll to keep its 300 ms lead ahead of
/// the feed on slower codecs.
pub const STEP_MS: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStep {
    Working,
    Finished,
    Failed(LocalMediaError),
}

pub trait MediaCodec {
    type Session: MediaSession;

    fn open(
        &mut self,
        kind: LocalMediaKind,
        path: &str,
        reader: &mut MediaReader,
    ) -> Result<Self::Session, LocalMediaError>;
}

pub trait MediaSession {
    fn step(&mut self, reader: &mut MediaReader, sink: &mut dyn MediaSink) -> SessionStep;

    /// Timed step used by paced sessions such as video; unpaced sessions ignore the clock.
    fn step_at(
        &mut self,
        reader: &mut MediaReader,
        sink: &mut dyn MediaSink,
        _now_ms: u32,
    ) -> SessionStep {
        self.step(reader, sink)
    }

    /// Whether the cooperative timer should keep calling `step`; idle text pages wait for a
    /// command instead of spinning every 5 ms.
    fn wants_step(&self) -> bool {
        true
    }

    /// Runs once after the sink opened, so a buffered session can gate playback on prefill.
    fn begin(&mut self, _sink: &mut dyn MediaSink) {}

    /// The page asked for its next window; text sessions arm one more bounded read.
    fn next(&mut self) {}

    /// Pauses a session that supports it; the worker stops stepping while paused.
    fn pause(&mut self) {}

    /// Resumes a paused session.
    fn resume(&mut self) {}

    /// Stops a session that is being replaced or stopped; the engine closes the sink.
    fn cancel(&mut self) {}
}

struct Active<S> {
    kind: LocalMediaKind,
    path: FilePath,
    generation: u16,
    reader: MediaReader,
    session: S,
}

pub struct MediaEngine<C: MediaCodec, S: MediaSink> {
    codec: C,
    sink: S,
    storage: SharedStorage,
    files: Option<&'static FilesHub>,
    active: Option<Active<C::Session>>,
}

impl<C: MediaCodec, S: MediaSink> MediaEngine<C, S> {
    pub fn new(
        codec: C,
        sink: S,
        storage: SharedStorage,
        files: Option<&'static FilesHub>,
    ) -> Self {
        Self {
            codec,
            sink,
            storage,
            files,
            active: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Applies one coordinator command; answers the single report it owes, if any.
    pub fn command(&mut self, command: MediaCommand) -> Option<MediaIntent> {
        match command {
            MediaCommand::Open {
                kind,
                path,
                generation,
            } => {
                self.cancel_active();
                let mut reader = MediaReader::new(self.storage, path);
                let session = match self.codec.open(kind, path.as_str(), &mut reader) {
                    Ok(session) => session,
                    Err(error) => {
                        log::warn!(
                            "[MEDIA] open {} {:?} failed: {error:?}",
                            kind.label(),
                            path.as_str()
                        );
                        return Some(MediaIntent::Failed {
                            kind,
                            path,
                            generation,
                            error,
                        });
                    }
                };
                if let Err(error) = self.sink.open(kind) {
                    let mut session = session;
                    session.cancel();
                    log::warn!(
                        "[MEDIA] sink for {} {} refused: {error:?}",
                        kind.label(),
                        path.as_str()
                    );
                    return Some(MediaIntent::Failed {
                        kind,
                        path,
                        generation,
                        error,
                    });
                }
                if let Some(files) = self.files
                    && files.protect_writer(path.as_str()).is_err()
                {
                    let mut session = session;
                    session.cancel();
                    self.sink.close();
                    return Some(MediaIntent::Failed {
                        kind,
                        path,
                        generation,
                        error: LocalMediaError::NotFound,
                    });
                }
                let mut session = session;
                session.begin(&mut self.sink);
                log::info!("[MEDIA] started {} {}", kind.label(), path.as_str());
                self.active = Some(Active {
                    kind,
                    path,
                    generation,
                    reader,
                    session,
                });
                Some(MediaIntent::Started {
                    kind,
                    path,
                    generation,
                })
            }
            MediaCommand::TextNext => {
                if let Some(active) = self.active.as_mut()
                    && active.kind == LocalMediaKind::Text
                {
                    active.session.next();
                }
                None
            }
            MediaCommand::Pause => {
                if let Some(active) = self.active.as_mut() {
                    active.session.pause();
                }
                None
            }
            MediaCommand::Resume => {
                if let Some(active) = self.active.as_mut() {
                    active.session.resume();
                }
                None
            }
            MediaCommand::Stop => {
                self.cancel_active();
                None
            }
        }
    }

    pub fn wants_step(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.session.wants_step())
    }

    /// Whether the active session's sink can accept its next slice right now.
    pub fn output_ready(&self) -> bool {
        self.active
            .as_ref()
            .is_none_or(|active| self.sink.step_ready(active.kind))
    }

    /// Runs one bounded slice of the active session; terminal results release the sink and
    /// produce the matching worker report.
    pub fn step(&mut self) -> Option<MediaIntent> {
        self.step_at(0)
    }

    /// Timed form of [`Self::step`], used by sessions that pace themselves against a clock.
    pub fn step_at(&mut self, now_ms: u32) -> Option<MediaIntent> {
        let active = self.active.as_mut()?;
        let step = active
            .session
            .step_at(&mut active.reader, &mut self.sink, now_ms);
        match step {
            SessionStep::Working => None,
            SessionStep::Finished => {
                let active = self.active.take().expect("active was just borrowed");
                self.unprotect(active.path);
                self.sink.close();
                log::info!(
                    "[MEDIA] finished {} {}",
                    active.kind.label(),
                    active.path.as_str()
                );
                Some(MediaIntent::Finished {
                    kind: active.kind,
                    path: active.path,
                    generation: active.generation,
                })
            }
            SessionStep::Failed(error) => {
                let mut active = self.active.take().expect("active was just borrowed");
                self.unprotect(active.path);
                active.session.cancel();
                self.sink.close();
                log::warn!(
                    "[MEDIA] {} {} failed: {error:?}",
                    active.kind.label(),
                    active.path.as_str()
                );
                Some(MediaIntent::Failed {
                    kind: active.kind,
                    path: active.path,
                    generation: active.generation,
                    error,
                })
            }
        }
    }

    fn unprotect(&self, path: FilePath) {
        if let Some(files) = self.files {
            let _ = files.unprotect_writer(path.as_str());
        }
    }

    fn cancel_active(&mut self) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        self.unprotect(active.path);
        active.session.cancel();
        self.sink.close();
        log::info!(
            "[MEDIA] stopped {} {}",
            active.kind.label(),
            active.path.as_str()
        );
    }
}

async fn report(bus: &'static IntentBus, intent: MediaIntent) {
    bus.send(Intent::Business(BusinessIntent::Media(intent)))
        .await;
}

pub async fn serve(
    media: &'static Media,
    bus: &'static IntentBus,
    storage: SharedStorage,
    speaker: Option<&'static crate::runtime::feature::playback::Shared>,
    files: Option<&'static FilesHub>,
) -> ! {
    let mut engine = MediaEngine::new(StoredCodec, DeviceSink::new(speaker, media), storage, files);
    let now_ms = || Instant::now().as_millis() as u32;
    loop {
        if engine.is_active() && engine.wants_step() && engine.output_ready() {
            let stepped = match select(
                media.to.receive(),
                Timer::after(Duration::from_millis(STEP_MS)),
            )
            .await
            {
                Either::First(command) => {
                    let answer = engine.command(command);
                    if let Some(intent) = answer {
                        report(bus, intent).await;
                    }
                    if engine.is_active() && engine.wants_step() {
                        engine.step_at(now_ms())
                    } else {
                        None
                    }
                }
                Either::Second(()) => engine.step_at(now_ms()),
            };
            if let Some(intent) = stepped {
                report(bus, intent).await;
            }
        } else if engine.is_active() && engine.wants_step() {
            // Waiting for the output slot: keep taking commands, poll the slot's release
            // without decoding a frame that could not be published anyway.
            if let Either::First(command) = select(
                media.to.receive(),
                Timer::after(Duration::from_millis(STEP_MS)),
            )
            .await
                && let Some(intent) = engine.command(command)
            {
                report(bus, intent).await;
            }
        } else {
            let command = media.to.receive().await;
            if let Some(intent) = engine.command(command) {
                report(bus, intent).await;
            }
        }
    }
}

#[embassy_executor::task]
pub async fn task(
    media: &'static Media,
    bus: &'static IntentBus,
    storage: SharedStorage,
    speaker: Option<&'static crate::runtime::feature::playback::Shared>,
    files: Option<&'static FilesHub>,
) {
    serve(media, bus, storage, speaker, files).await
}

/// One buffer block no longer than the reader's chunk bound; decoders reuse it across steps.
pub const fn chunk_limit() -> usize {
    MEDIA_CHUNK_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::rc::Rc;
    use alloc::vec::Vec;
    use core::cell::RefCell;
    use iot_core::drivers::media::REMOTE_JPEG_MAX;
    use iot_core::drivers::storage::{MemoryStorage, Storage};

    #[derive(Default)]
    struct Log {
        opened: Vec<LocalMediaKind>,
        closed: u32,
        pcm: Vec<i16>,
        fail_pcm: bool,
        fail_open: Option<LocalMediaError>,
        room: usize,
        video_frames: u32,
        video_len: usize,
        drop_next_video: bool,
        output_blocked: bool,
    }

    struct FakeSink {
        log: Rc<RefCell<Log>>,
    }

    impl FakeSink {
        fn new(log: Rc<RefCell<Log>>) -> Self {
            Self { log }
        }
    }

    impl MediaSink for FakeSink {
        fn open(&mut self, kind: LocalMediaKind) -> Result<(), LocalMediaError> {
            if let Some(error) = self.log.borrow().fail_open {
                return Err(error);
            }
            self.log.borrow_mut().opened.push(kind);
            Ok(())
        }

        fn room(&self) -> usize {
            self.log.borrow().room
        }

        fn pcm(&mut self, samples: &[i16]) -> Result<(), LocalMediaError> {
            let mut log = self.log.borrow_mut();
            if log.fail_pcm {
                return Err(LocalMediaError::Decode);
            }
            log.pcm.extend_from_slice(samples);
            Ok(())
        }

        fn step_ready(&self, kind: LocalMediaKind) -> bool {
            kind != LocalMediaKind::Video || !self.log.borrow().output_blocked
        }

        fn publish_video(&mut self, rgb: &[u8]) -> bool {
            let mut log = self.log.borrow_mut();
            if log.drop_next_video {
                log.drop_next_video = false;
                return false;
            }
            log.video_frames += 1;
            log.video_len = rgb.len();
            true
        }

        fn close(&mut self) {
            self.log.borrow_mut().closed += 1;
        }
    }

    #[derive(Default)]
    struct CodecState {
        opens: u32,
        cancels: u32,
        fail_open: Option<LocalMediaError>,
        fail_step: Option<LocalMediaError>,
        bytes_per_step: usize,
        total_bytes: usize,
        finish: bool,
    }

    struct FakeCodec {
        state: Rc<RefCell<CodecState>>,
    }

    struct FakeSession {
        state: Rc<RefCell<CodecState>>,
        scratch: [u8; 512],
    }

    impl MediaSession for FakeSession {
        fn step(&mut self, reader: &mut MediaReader, sink: &mut dyn MediaSink) -> SessionStep {
            let mut state = self.state.borrow_mut();
            if let Some(error) = state.fail_step.take() {
                return SessionStep::Failed(error);
            }
            let want = state.bytes_per_step.min(self.scratch.len());
            drop(state);
            let count = match reader.read(&mut self.scratch[..want]) {
                Ok(count) => count,
                Err(error) => return SessionStep::Failed(error),
            };
            self.state.borrow_mut().total_bytes += count;
            if count == 0 {
                return if self.state.borrow().finish {
                    SessionStep::Finished
                } else {
                    SessionStep::Working
                };
            }
            if sink.room() >= 4 {
                // Four fake samples per block; only the counts matter to the test.
                if let Err(error) = sink.pcm(&[1, 2, 3, 4]) {
                    return SessionStep::Failed(error);
                }
            }
            SessionStep::Working
        }

        fn cancel(&mut self) {
            self.state.borrow_mut().cancels += 1;
        }
    }

    impl MediaCodec for FakeCodec {
        type Session = FakeSession;

        fn open(
            &mut self,
            kind: LocalMediaKind,
            path: &str,
            reader: &mut MediaReader,
        ) -> Result<Self::Session, LocalMediaError> {
            self.state.borrow_mut().opens += 1;
            if let Some(error) = self.state.borrow().fail_open {
                return Err(error);
            }
            if kind == LocalMediaKind::Text && path == "missing.txt" {
                return Err(LocalMediaError::NotFound);
            }
            // Opening validates the path exists by reading the first block.
            let mut head = [0u8; 1];
            let _ = reader.read(&mut head);
            Ok(FakeSession {
                state: Rc::clone(&self.state),
                scratch: [0; 512],
            })
        }
    }

    fn shared_storage_with(path: &str, bytes: &[u8]) -> SharedStorage {
        let mut storage = MemoryStorage::new(1 << 20);
        let mut parent = alloc::string::String::new();
        if let Some((dir, _)) = path.rsplit_once('/') {
            for part in dir.split('/') {
                if !parent.is_empty() {
                    parent.push('/');
                }
                parent.push_str(part);
                let _ = storage.mkdir(&parent);
            }
        }
        storage
            .write(path, 0, bytes)
            .expect("fixture file is written");
        SharedStorage::new(Box::new(storage))
    }

    struct Harness {
        engine: MediaEngine<FakeCodec, FakeSink>,
        log: Rc<RefCell<Log>>,
        codec: Rc<RefCell<CodecState>>,
    }

    fn harness(path: &str, bytes: &[u8]) -> Harness {
        let log = Rc::new(RefCell::new(Log {
            room: 64,
            ..Log::default()
        }));
        let codec = Rc::new(RefCell::new(CodecState {
            bytes_per_step: 700,
            finish: true,
            ..CodecState::default()
        }));
        let engine = MediaEngine::new(
            FakeCodec {
                state: Rc::clone(&codec),
            },
            FakeSink::new(Rc::clone(&log)),
            shared_storage_with(path, bytes),
            None,
        );
        Harness { engine, log, codec }
    }

    fn path(name: &str) -> FilePath {
        FilePath::parse(name).expect("valid fixture path")
    }

    #[test]
    fn reader_reads_chunks_across_boundaries_and_maps_storage_errors() {
        let bytes: Vec<u8> = (0..(MEDIA_CHUNK_BYTES + 137))
            .map(|i| (i % 251) as u8)
            .collect();
        let storage = shared_storage_with("big.bin", &bytes);
        let mut reader = MediaReader::new(storage, path("big.bin"));
        assert_eq!(reader.path(), "big.bin");
        assert_eq!(reader.position(), 0);
        let mut got = Vec::new();
        let mut chunk = [0u8; 1000];
        loop {
            let count = reader.read(&mut chunk).expect("reads");
            if count == 0 {
                break;
            }
            got.extend_from_slice(&chunk[..count]);
        }
        assert_eq!(got, bytes);
        assert_eq!(reader.position(), bytes.len() as u64);
        assert!(reader.is_eof());

        let mut missing = MediaReader::new(storage, path("missing.bin"));
        let mut byte = [0u8; 1];
        assert_eq!(missing.read(&mut byte), Err(LocalMediaError::NotFound));

        let mut empty_storage = SharedStorage::new(Box::new(MemoryStorage::new(1024)));
        let mut empty = MediaReader::new(empty_storage, path("empty.bin"));
        empty_storage
            .write("empty.bin", 0, b"")
            .expect("an empty file exists");
        assert_eq!(empty.read(&mut byte), Ok(0));
    }

    #[test]
    fn reader_handles_sizes_around_the_chunk_boundary() {
        for size in [
            MEDIA_CHUNK_BYTES - 1,
            MEDIA_CHUNK_BYTES,
            MEDIA_CHUNK_BYTES + 1,
            MEDIA_CHUNK_BYTES * 2,
        ] {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 239) as u8).collect();
            let storage = shared_storage_with("tone.wav", &bytes);
            let mut reader = MediaReader::new(storage, path("tone.wav"));
            let mut got = Vec::new();
            let mut chunk = [0u8; 333];
            loop {
                let count = reader.read(&mut chunk).expect("reads");
                if count == 0 {
                    break;
                }
                got.extend_from_slice(&chunk[..count]);
            }
            assert_eq!(got, bytes, "size={size}");
            assert_eq!(reader.position(), size as u64);
            assert!(reader.is_eof());

            let storage = shared_storage_with("tone.wav", &bytes);
            let mut exact = MediaReader::new(storage, path("tone.wav"));
            let mut out = alloc::vec![0u8; size];
            if size == 0 {
                assert!(!exact.read_exact(&mut out).unwrap());
            } else {
                assert!(exact.read_exact(&mut out).unwrap());
                assert_eq!(out, bytes);
                assert!(!exact.read_exact(&mut [0u8; 1]).unwrap());
            }
        }

        // A short file with read_exact returns false and leaves the tail read.
        let storage = shared_storage_with("short.bin", b"abc");
        let mut reader = MediaReader::new(storage, path("short.bin"));
        let mut out = [0u8; 8];
        assert!(!reader.read_exact(&mut out).unwrap());
        assert_eq!(&out[..3], b"abc");
        assert_eq!(reader.read_byte().unwrap(), None);
    }

    #[test]
    fn open_reports_started_steps_to_finish_and_closes_the_sink() {
        let bytes = alloc::vec![7u8; MEDIA_CHUNK_BYTES * 2 + 53];
        let mut h = harness("music/a.wav", &bytes);
        let p = path("music/a.wav");
        let started = h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: p,
            generation: 4,
        });
        assert_eq!(
            started,
            Some(MediaIntent::Started {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 4,
            })
        );
        assert!(h.engine.is_active());
        assert_eq!(h.log.borrow().opened, alloc::vec![LocalMediaKind::Music]);

        let mut finished = None;
        for _ in 0..20 {
            if let Some(intent) = h.engine.step() {
                finished = Some(intent);
                break;
            }
        }
        assert_eq!(
            finished,
            Some(MediaIntent::Finished {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 4,
            })
        );
        assert!(!h.engine.is_active());
        assert_eq!(h.log.borrow().closed, 1);
        assert!(h.log.borrow().pcm.len() >= 4);
        assert_eq!(h.engine.step(), None);
    }

    #[test]
    fn stop_cancels_session_releases_sink_and_stays_silent() {
        let mut h = harness("music/a.ogg", b"abc");
        let p = path("music/a.ogg");
        h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: p,
            generation: 1,
        });
        assert_eq!(h.engine.command(MediaCommand::Stop), None);
        assert!(!h.engine.is_active());
        assert_eq!(h.log.borrow().closed, 1);
        assert_eq!(h.codec.borrow().cancels, 1);
        assert_eq!(h.engine.command(MediaCommand::Stop), None);
        assert_eq!(h.log.borrow().closed, 1);
        assert_eq!(h.engine.step(), None);
    }

    #[test]
    fn opening_another_file_replaces_the_active_session() {
        let mut h = harness("music/a.mp3", b"first");
        let first = path("music/a.mp3");
        h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: first,
            generation: 1,
        });
        h.engine.step();
        let second = path("music/b.flac");
        let started = h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: second,
            generation: 2,
        });
        assert_eq!(
            started,
            Some(MediaIntent::Started {
                kind: LocalMediaKind::Music,
                path: second,
                generation: 2,
            })
        );
        assert_eq!(h.codec.borrow().cancels, 1);
        assert_eq!(h.log.borrow().closed, 1);
        assert_eq!(
            h.log.borrow().opened,
            alloc::vec![LocalMediaKind::Music, LocalMediaKind::Music]
        );
    }

    #[test]
    fn codec_failure_reports_the_failed_generation_without_opening_the_sink() {
        let mut h = harness("other.txt", b"x");
        let p = path("missing.txt");
        let failed = h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Text,
            path: p,
            generation: 9,
        });
        assert_eq!(
            failed,
            Some(MediaIntent::Failed {
                kind: LocalMediaKind::Text,
                path: p,
                generation: 9,
                error: LocalMediaError::NotFound,
            })
        );
        assert!(h.log.borrow().opened.is_empty());
        assert!(!h.engine.is_active());

        let mut h = harness("music/a.wav", b"x");
        h.codec.borrow_mut().fail_open = Some(LocalMediaError::Unsupported);
        let p = path("music/a.wav");
        assert_eq!(
            h.engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 2,
            }),
            Some(MediaIntent::Failed {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 2,
                error: LocalMediaError::Unsupported,
            })
        );
        assert!(h.log.borrow().opened.is_empty());
    }

    #[test]
    fn sink_failure_cancels_the_session_and_reports_the_error() {
        let mut h = harness("music/a.wav", b"abc");
        h.log.borrow_mut().fail_open = Some(LocalMediaError::NoOutput);
        let p = path("music/a.wav");
        assert_eq!(
            h.engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 3,
            }),
            Some(MediaIntent::Failed {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 3,
                error: LocalMediaError::NoOutput,
            })
        );
        assert!(!h.engine.is_active());
        assert_eq!(h.codec.borrow().cancels, 1);
        assert_eq!(h.log.borrow().closed, 0);
    }

    #[test]
    fn an_active_session_protects_its_file_from_delete_and_rename() {
        let mut storage = MemoryStorage::new(1 << 20);
        storage.mkdir("music").expect("fixture dir");
        storage
            .write("music/locked.wav", 0, b"abcdef")
            .expect("fixture file");
        let shared = SharedStorage::new(Box::new(storage));
        let hub = crate::runtime::feature::files::FilesHub::shared(shared, None);
        let log = Rc::new(RefCell::new(Log {
            room: 64,
            ..Log::default()
        }));
        let codec = Rc::new(RefCell::new(CodecState {
            bytes_per_step: 700,
            finish: true,
            ..CodecState::default()
        }));
        let mut engine = MediaEngine::new(
            FakeCodec {
                state: Rc::clone(&codec),
            },
            FakeSink::new(Rc::clone(&log)),
            shared,
            Some(hub),
        );
        let p = path("music/locked.wav");
        assert!(matches!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 1,
            }),
            Some(MediaIntent::Started { .. })
        ));
        assert_eq!(hub.delete("music/locked.wav"), Err("busy"));
        assert_eq!(
            hub.rename("music/locked.wav", "music/moved.wav"),
            Err("busy")
        );
        engine.command(MediaCommand::Stop);
        assert!(hub.delete("music/locked.wav").is_ok());
    }

    #[test]
    fn a_text_session_publishes_one_page_per_next_command_and_clears_on_stop() {
        let mut storage = SharedStorage::new(Box::new(MemoryStorage::new(8192)));
        let mut text = alloc::string::String::new();
        for index in 0..30 {
            text.push_str(&alloc::format!("line {index:02} window text\n"));
        }
        storage.mkdir("notes").expect("fixture dir");
        storage
            .write("notes/a.txt", 0, text.as_bytes())
            .expect("fixture file");
        let media = alloc::boxed::Box::leak(alloc::boxed::Box::new(Media::new()));
        let mut engine = MediaEngine::new(StoredCodec, DeviceSink::new(None, media), storage, None);
        let p = path("notes/a.txt");
        assert_eq!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Text,
                path: p,
                generation: 1,
            }),
            Some(MediaIntent::Started {
                kind: LocalMediaKind::Text,
                path: p,
                generation: 1,
            })
        );
        assert!(engine.wants_step());
        let mut seen = 0;
        let mut first = None;
        for _ in 0..64 {
            assert_eq!(engine.step(), None, "a text session stays active");
            if let Some(page) = media.text.latest(&mut seen) {
                first = Some(page);
                break;
            }
        }
        let first = first.expect("the first page lands");
        assert_eq!(first.page, 1);
        assert!(first.more);
        assert!(!engine.wants_step(), "an idle page waits for TextNext");
        assert!(media.text.latest(&mut seen).is_none());

        assert_eq!(engine.command(MediaCommand::TextNext), None);
        assert!(engine.wants_step());
        let mut second = None;
        for _ in 0..64 {
            assert_eq!(engine.step(), None);
            if let Some(page) = media.text.latest(&mut seen) {
                second = Some(page);
                break;
            }
        }
        let second = second.expect("the next page lands");
        assert_eq!(second.page, 2);
        assert_ne!(first.bytes(), second.bytes());

        assert_eq!(engine.command(MediaCommand::Stop), None);
        let cleared = media
            .text
            .latest(&mut seen)
            .expect("stopping clears the shared text");
        assert!(!cleared.file);
        assert!(!engine.is_active());
    }

    fn video_frame(width: usize, height: usize, color: u16) -> Vec<u8> {
        let mut src = alloc::vec![0u8; width * height * 2];
        let (lo, hi) = (color as u8, (color >> 8) as u8);
        for pixel in src.chunks_exact_mut(2) {
            pixel[0] = hi;
            pixel[1] = lo;
        }
        let mut out = alloc::vec![0u8; REMOTE_JPEG_MAX];
        let len = iot_core::drivers::media::encode_jpeg565(&src, width, height, 1, 100, &mut out)
            .expect("fixture encodes");
        out.truncate(len);
        out
    }

    fn video_engine(
        path: &str,
        bytes: &[u8],
    ) -> (MediaEngine<StoredCodec, FakeSink>, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log {
            room: 64,
            ..Log::default()
        }));
        let engine = MediaEngine::new(
            StoredCodec,
            FakeSink::new(Rc::clone(&log)),
            shared_storage_with(path, bytes),
            None,
        );
        (engine, log)
    }

    #[test]
    fn video_open_rejects_unknown_truncated_corrupt_and_oversized_files() {
        let p = path("clip.mjpg");
        let cases: [(Vec<u8>, LocalMediaError); 5] = [
            (b"not a jpeg".to_vec(), LocalMediaError::Unsupported),
            (
                alloc::vec![0xFF, 0xD8, 0x00, 0x01, 0xFF],
                LocalMediaError::Decode,
            ),
            (
                alloc::vec![0xFF, 0xD8, 0x12, 0x34, 0xFF, 0xD9],
                LocalMediaError::Decode,
            ),
            (video_frame(160, 120, 0xF800), LocalMediaError::Unsupported),
            (
                {
                    let mut big = alloc::vec![0u8; REMOTE_JPEG_MAX + 16];
                    big[0] = 0xFF;
                    big[1] = 0xD8;
                    big
                },
                LocalMediaError::TooLarge,
            ),
        ];
        for (index, (bytes, error)) in cases.into_iter().enumerate() {
            let (mut engine, log) = video_engine("clip.mjpg", &bytes);
            assert_eq!(
                engine.command(MediaCommand::Open {
                    kind: LocalMediaKind::Video,
                    path: p,
                    generation: index as u16 + 1,
                }),
                Some(MediaIntent::Failed {
                    kind: LocalMediaKind::Video,
                    path: p,
                    generation: index as u16 + 1,
                    error,
                }),
                "case {index}"
            );
            assert!(
                log.borrow().opened.is_empty(),
                "case {index} never opens the sink"
            );
            assert!(!engine.is_active(), "case {index}");
        }
    }

    #[test]
    fn video_session_paces_pauses_resumes_and_finishes_across_chunks() {
        let mut file = Vec::new();
        file.extend_from_slice(&video_frame(320, 240, 0xF800));
        // Junk between frames pushes the sequence across several file chunks so the scanner
        // must keep its marker state and the unconsumed chunk tail across reads.
        file.extend(alloc::vec![0u8; MEDIA_CHUNK_BYTES + 517]);
        file.extend_from_slice(&video_frame(320, 240, 0x07E0));
        file.extend(alloc::vec![0u8; MEDIA_CHUNK_BYTES - 1024]);
        file.extend_from_slice(&video_frame(320, 240, 0x001F));
        assert!(file.len() > MEDIA_CHUNK_BYTES * 2);
        let (mut engine, log) = video_engine("clip.mjpg", &file);
        let p = path("clip.mjpg");
        assert_eq!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Video,
                path: p,
                generation: 2,
            }),
            Some(MediaIntent::Started {
                kind: LocalMediaKind::Video,
                path: p,
                generation: 2,
            })
        );
        assert_eq!(log.borrow().opened, alloc::vec![LocalMediaKind::Video]);
        assert!(engine.wants_step());

        // The first frame publishes on the first step, then nothing until the 10 fps deadline.
        assert_eq!(engine.step_at(1_000), None);
        assert_eq!(log.borrow().video_frames, 1);
        assert_eq!(
            log.borrow().video_len,
            iot_core::drivers::media::LOCAL_VIDEO_RGB_BYTES
        );
        assert_eq!(engine.step_at(1_050), None);
        assert_eq!(log.borrow().video_frames, 1);
        assert_eq!(engine.command(MediaCommand::Pause), None);
        assert!(!engine.wants_step());
        assert_eq!(engine.step_at(1_300), None);
        assert_eq!(log.borrow().video_frames, 1);
        assert_eq!(engine.command(MediaCommand::Resume), None);
        assert!(engine.wants_step());
        // The overdue deadline fires at once, then paces the third frame.
        assert_eq!(engine.step_at(1_300), None);
        assert_eq!(log.borrow().video_frames, 2);
        assert_eq!(engine.step_at(1_399), None);
        assert_eq!(log.borrow().video_frames, 2);
        assert_eq!(engine.step_at(1_400), None);
        assert_eq!(log.borrow().video_frames, 3);
        assert_eq!(
            engine.step_at(1_500),
            Some(MediaIntent::Finished {
                kind: LocalMediaKind::Video,
                path: p,
                generation: 2,
            })
        );
        assert!(!engine.is_active());
        assert_eq!(log.borrow().closed, 1);
        assert_eq!(engine.step_at(1_600), None);
    }

    #[test]
    fn video_drops_a_frame_when_the_slot_is_busy_and_keeps_playing() {
        let mut file = Vec::new();
        file.extend_from_slice(&video_frame(320, 240, 0xF800));
        file.extend_from_slice(&video_frame(320, 240, 0x001F));
        let (mut engine, log) = video_engine("clip.mjpg", &file);
        let p = path("clip.mjpg");
        assert!(matches!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Video,
                path: p,
                generation: 1,
            }),
            Some(MediaIntent::Started { .. })
        ));
        log.borrow_mut().drop_next_video = true;
        assert_eq!(engine.step_at(0), None);
        assert_eq!(log.borrow().video_frames, 0);
        assert_eq!(engine.step_at(100), None);
        assert_eq!(
            log.borrow().video_frames,
            1,
            "the next frame still publishes"
        );
        assert!(engine.is_active());
    }

    #[test]
    fn video_waits_for_a_free_output_slot_before_stepping() {
        let mut file = Vec::new();
        file.extend_from_slice(&video_frame(320, 240, 0xF800));
        file.extend_from_slice(&video_frame(320, 240, 0x001F));
        let (mut engine, log) = video_engine("clip.mjpg", &file);
        let p = path("clip.mjpg");
        assert!(matches!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Video,
                path: p,
                generation: 1,
            }),
            Some(MediaIntent::Started { .. })
        ));
        assert!(engine.wants_step());
        assert!(engine.output_ready());
        log.borrow_mut().output_blocked = true;
        assert!(engine.wants_step());
        assert!(!engine.output_ready(), "a blocked sink stops video steps");
        log.borrow_mut().output_blocked = false;
        assert!(engine.output_ready());
        assert_eq!(engine.step_at(0), None);
        assert_eq!(log.borrow().video_frames, 1);
    }

    #[test]
    fn step_failure_releases_the_sink_and_reports_once() {
        let mut h = harness("music/a.wav", b"abcdef");
        let p = path("music/a.wav");
        h.engine.command(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: p,
            generation: 5,
        });
        h.codec.borrow_mut().fail_step = Some(LocalMediaError::Decode);
        assert_eq!(
            h.engine.step(),
            Some(MediaIntent::Failed {
                kind: LocalMediaKind::Music,
                path: p,
                generation: 5,
                error: LocalMediaError::Decode,
            })
        );
        assert!(!h.engine.is_active());
        assert_eq!(h.log.borrow().closed, 1);
        assert_eq!(h.engine.step(), None);
    }
}
