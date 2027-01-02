//! The real format decoders. The text, music and video sessions plug in here as their stages
//! land; until a format has a session, opening it reports unsupported instead of pretending.

use alloc::boxed::Box;
use alloc::vec;

use iot_core::drivers::media::{LOCAL_VIDEO_RGB_BYTES, REMOTE_JPEG_MAX};
use iot_core::media::MusicPlayer;
use iot_core::media::mjpeg::{MjpegScanner, decode_frame};

use crate::shared::model::{LocalMediaError, LocalMediaKind};
use crate::shared::text::{TEXT_MAX_BYTES, TEXT_WINDOW_BYTES, TextDecoder, TextPageData};

use super::reader::{MEDIA_CHUNK_BYTES, MediaReader};
use super::{MediaCodec, MediaSession, MediaSink, SessionStep};

const PAGE_TARGET_BYTES: usize = 384;
const PAGE_MAX_LINES: usize = 12;
const RAW_CHUNK: usize = 64;
const STEPS_PER_CALL: usize = 8;

/// How much decoded 16 kHz mono PCM is kept queued ahead of the speaker (300 ms). A codec
/// block plus a card read can stall the worker past a smaller lead, so playback starts only
/// after this prefill and the worker tops it back up as the feed drains it.
const MUSIC_PREFILL_SAMPLES: usize = 4_800;
const MUSIC_CHUNK_SAMPLES: usize = 256;
const MUSIC_STEPS_PER_CALL: usize = 8;
const MUSIC_HEAD_BYTES: usize = 64;

/// Fixed video cadence: the worker wakes between frames and publishes at most 10 fps.
const VIDEO_FRAME_MS: u32 = 100;

pub struct StoredCodec;

pub enum StoredSession {
    Text(Box<TextSession>),
    Music(MusicSession),
    Video(Box<VideoSession>),
}

impl MediaSession for StoredSession {
    fn step(&mut self, reader: &mut MediaReader, sink: &mut dyn MediaSink) -> SessionStep {
        match self {
            Self::Text(session) => session.step(reader, sink),
            Self::Music(session) => session.step(reader, sink),
            Self::Video(session) => session.step_at(reader, sink, 0),
        }
    }

    fn step_at(
        &mut self,
        reader: &mut MediaReader,
        sink: &mut dyn MediaSink,
        now_ms: u32,
    ) -> SessionStep {
        match self {
            Self::Text(session) => session.step(reader, sink),
            Self::Music(session) => session.step(reader, sink),
            Self::Video(session) => session.step_at(reader, sink, now_ms),
        }
    }

    fn begin(&mut self, sink: &mut dyn MediaSink) {
        if let Self::Music(session) = self {
            session.begin(sink);
        }
    }

    fn wants_step(&self) -> bool {
        match self {
            Self::Text(session) => session.wants_step(),
            Self::Music(session) => session.wants_step(),
            Self::Video(session) => session.wants_step(),
        }
    }

    fn next(&mut self) {
        match self {
            Self::Text(session) => session.next(),
            Self::Music(_) | Self::Video(_) => {}
        }
    }

    fn pause(&mut self) {
        if let Self::Video(session) = self {
            session.pause();
        }
    }

    fn resume(&mut self) {
        if let Self::Video(session) = self {
            session.resume();
        }
    }
}

impl MediaCodec for StoredCodec {
    type Session = StoredSession;

    fn open(
        &mut self,
        kind: LocalMediaKind,
        _path: &str,
        reader: &mut MediaReader,
    ) -> Result<Self::Session, LocalMediaError> {
        match kind {
            LocalMediaKind::Text => Ok(StoredSession::Text(Box::new(TextSession::new()))),
            LocalMediaKind::Music => Ok(StoredSession::Music(MusicSession::open(reader)?)),
            LocalMediaKind::Video => {
                Ok(StoredSession::Video(Box::new(VideoSession::open(reader)?)))
            }
            LocalMediaKind::None => Err(LocalMediaError::Unsupported),
        }
    }
}

pub struct MusicSession {
    player: Box<MusicPlayer>,
    out: Box<[i16; MUSIC_CHUNK_SAMPLES]>,
    input_done: bool,
    gate_released: bool,
}

impl MusicSession {
    fn open(reader: &mut MediaReader) -> Result<Self, LocalMediaError> {
        // Sniffing happens on the first bytes only; the rest streams through step().
        let mut head = [0u8; MUSIC_HEAD_BYTES];
        let count = reader.read(&mut head)?;
        let player = MusicPlayer::open(&head[..count])?;
        Ok(Self {
            player: Box::new(player),
            out: Box::new([0; MUSIC_CHUNK_SAMPLES]),
            input_done: false,
            gate_released: false,
        })
    }

    fn begin(&mut self, sink: &mut dyn MediaSink) {
        sink.set_start_threshold(MUSIC_PREFILL_SAMPLES);
    }

    fn wants_step(&self) -> bool {
        true
    }

    fn step(&mut self, reader: &mut MediaReader, sink: &mut dyn MediaSink) -> SessionStep {
        for _ in 0..MUSIC_STEPS_PER_CALL {
            if self.player.is_finished() {
                if !self.gate_released {
                    // A file shorter than the prefill target still has to play.
                    sink.set_start_threshold(0);
                    self.gate_released = true;
                }
                return if sink.pending() == 0 {
                    SessionStep::Finished
                } else {
                    SessionStep::Working
                };
            }
            let pending = sink.pending();
            if pending >= MUSIC_PREFILL_SAMPLES {
                return SessionStep::Working;
            }
            let room = sink.room();
            if room == 0 {
                return SessionStep::Working;
            }
            let want = (MUSIC_PREFILL_SAMPLES - pending)
                .min(room)
                .min(MUSIC_CHUNK_SAMPLES);
            let got = match self.player.decode(&mut self.out[..want]) {
                Ok(got) => got,
                Err(error) => return SessionStep::Failed(error),
            };
            if got > 0 {
                if let Err(error) = sink.pcm(&self.out[..got]) {
                    return SessionStep::Failed(error);
                }
                continue;
            }
            if self.player.is_finished() {
                continue;
            }
            if self.input_done {
                return SessionStep::Failed(LocalMediaError::Decode);
            }
            if self.player.input_room() == 0 {
                return SessionStep::Failed(LocalMediaError::Decode);
            }
            let dst = self.player.input_buf();
            let read = match reader.read(dst) {
                Ok(read) => read,
                Err(error) => return SessionStep::Failed(error),
            };
            if read == 0 {
                self.player.finish_input();
                self.input_done = true;
            } else {
                self.player.commit_input(read);
            }
        }
        SessionStep::Working
    }
}

/// Bare MJPEG sequence playback: streaming scan, one JPEG frame buffer, one RGB workspace and
/// a fixed 10 fps deadline that starts after the first frame publishes.
pub struct VideoSession {
    scanner: MjpegScanner,
    frame: Box<[u8]>,
    rgb: Box<[u8]>,
    chunk: Box<[u8]>,
    chunk_pos: usize,
    chunk_len: usize,
    input_done: bool,
    have_frame: bool,
    next_ms: Option<u32>,
    paused: bool,
}

impl VideoSession {
    fn open(reader: &mut MediaReader) -> Result<Self, LocalMediaError> {
        let mut session = Self {
            scanner: MjpegScanner::new(),
            frame: vec![0u8; REMOTE_JPEG_MAX].into_boxed_slice(),
            rgb: vec![0u8; LOCAL_VIDEO_RGB_BYTES].into_boxed_slice(),
            chunk: vec![0u8; MEDIA_CHUNK_BYTES].into_boxed_slice(),
            chunk_pos: 0,
            chunk_len: 0,
            input_done: false,
            have_frame: false,
            next_ms: None,
            paused: false,
        };
        let len = session
            .read_frame(reader)?
            .ok_or(LocalMediaError::Unsupported)?;
        // Validate the first frame's format and geometry before the sink opens.
        decode_frame(&session.frame[..len], &mut session.rgb)?;
        session.have_frame = true;
        Ok(session)
    }

    fn wants_step(&self) -> bool {
        !self.paused
    }

    fn pause(&mut self) {
        self.paused = true;
    }

    fn resume(&mut self) {
        self.paused = false;
    }

    /// Scans forward until one complete JPEG frame is in `frame`, keeping the unconsumed tail
    /// of the current file chunk for the next call.
    fn read_frame(&mut self, reader: &mut MediaReader) -> Result<Option<usize>, LocalMediaError> {
        loop {
            if self.chunk_pos >= self.chunk_len {
                if self.input_done {
                    return self.scanner.finish().map(|()| None);
                }
                let read = reader.read(&mut self.chunk)?;
                if read == 0 {
                    self.input_done = true;
                    return self.scanner.finish().map(|()| None);
                }
                self.chunk_len = read;
                self.chunk_pos = 0;
            }
            let outcome = self
                .scanner
                .scan(&self.chunk[self.chunk_pos..self.chunk_len], &mut self.frame)?;
            self.chunk_pos += outcome.consumed;
            if let Some(len) = outcome.frame_len {
                return Ok(Some(len));
            }
        }
    }

    fn publish(&self, sink: &mut dyn MediaSink) {
        // A busy front slot drops this frame; the next deadline tries again.
        let _ = sink.publish_video(&self.rgb);
    }

    fn step_at(
        &mut self,
        reader: &mut MediaReader,
        sink: &mut dyn MediaSink,
        now_ms: u32,
    ) -> SessionStep {
        if self.paused {
            return SessionStep::Working;
        }
        if self.have_frame {
            self.have_frame = false;
            self.publish(sink);
            self.next_ms = Some(now_ms.wrapping_add(VIDEO_FRAME_MS));
            return SessionStep::Working;
        }
        let Some(next) = self.next_ms else {
            self.next_ms = Some(now_ms.wrapping_add(VIDEO_FRAME_MS));
            return SessionStep::Working;
        };
        if (now_ms.wrapping_sub(next) as i32) < 0 {
            return SessionStep::Working;
        }
        // The next deadline is anchored before the decode so a slow frame cannot exceed the cap.
        self.next_ms = Some(now_ms.wrapping_add(VIDEO_FRAME_MS));
        let len = match self.read_frame(reader) {
            Ok(Some(len)) => len,
            Ok(None) => return SessionStep::Finished,
            Err(error) => return SessionStep::Failed(error),
        };
        if let Err(error) = decode_frame(&self.frame[..len], &mut self.rgb) {
            return SessionStep::Failed(error);
        }
        self.publish(sink);
        SessionStep::Working
    }
}

pub struct TextSession {
    decoder: TextDecoder,
    pending: [u8; TEXT_WINDOW_BYTES],
    pending_len: usize,
    raw_read: usize,
    input_done: bool,
    limited: bool,
    error: Option<LocalMediaError>,
    page: u16,
    need_page: bool,
    has_more: bool,
}

impl TextSession {
    fn new() -> Self {
        Self {
            decoder: TextDecoder::new(),
            pending: [0; TEXT_WINDOW_BYTES],
            pending_len: 0,
            raw_read: 0,
            input_done: false,
            limited: false,
            error: None,
            page: 0,
            need_page: true,
            has_more: false,
        }
    }

    fn next(&mut self) {
        if !self.need_page && self.has_more {
            self.need_page = true;
        }
    }

    fn wants_step(&self) -> bool {
        self.need_page
    }

    fn step(&mut self, reader: &mut MediaReader, sink: &mut dyn MediaSink) -> SessionStep {
        if !self.need_page {
            return SessionStep::Working;
        }
        for _ in 0..STEPS_PER_CALL {
            if let Some(error) = self.error {
                return SessionStep::Failed(error);
            }
            if self.can_emit() {
                self.emit(sink);
                return SessionStep::Working;
            }
            if self.input_done {
                self.emit(sink);
                return SessionStep::Working;
            }
            self.read_some(reader);
        }
        SessionStep::Working
    }

    fn can_emit(&self) -> bool {
        self.pending_len >= PAGE_TARGET_BYTES
            || self.count_breaks() >= PAGE_MAX_LINES
            || self.pending_len >= TEXT_WINDOW_BYTES
    }

    fn count_breaks(&self) -> usize {
        self.pending[..self.pending_len]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count()
    }

    fn read_some(&mut self, reader: &mut MediaReader) {
        let mut raw = [0u8; RAW_CHUNK];
        let want = TEXT_MAX_BYTES.saturating_sub(self.raw_read).min(RAW_CHUNK);
        if want == 0 {
            self.probe_limit(reader);
            return;
        }
        let read = match reader.read(&mut raw[..want]) {
            Ok(read) => read,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if read == 0 {
            self.finish_input();
            return;
        }
        self.raw_read += read;
        let mut decoded = [0u8; RAW_CHUNK * 3 + 16];
        let decoded_len = self.decoder.decode(&raw[..read], &mut decoded);
        self.append_pending(&decoded[..decoded_len]);
        if self.raw_read >= TEXT_MAX_BYTES {
            self.probe_limit(reader);
        }
    }

    fn probe_limit(&mut self, reader: &mut MediaReader) {
        let mut extra = [0u8; 1];
        match reader.read(&mut extra) {
            Ok(0) => {}
            Ok(_) => self.limited = true,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        }
        self.finish_input();
    }

    fn finish_input(&mut self) {
        if self.input_done {
            return;
        }
        let mut out = [0u8; 32];
        let n = self.decoder.finish(&mut out);
        self.append_pending(&out[..n]);
        self.input_done = true;
    }

    fn append_pending(&mut self, bytes: &[u8]) {
        let room = TEXT_WINDOW_BYTES.saturating_sub(self.pending_len);
        let take = bytes.len().min(room);
        self.pending[self.pending_len..self.pending_len + take].copy_from_slice(&bytes[..take]);
        self.pending_len += take;
    }

    fn emit(&mut self, sink: &mut dyn MediaSink) {
        let cut = self.split_point();
        let len = cut.min(TEXT_WINDOW_BYTES);
        let mut page = TextPageData {
            file: true,
            page: self.page.saturating_add(1),
            more: false,
            limited: self.limited,
            len: len as u16,
            window: [0; TEXT_WINDOW_BYTES],
        };
        page.window[..len].copy_from_slice(&self.pending[..len]);
        self.pending.copy_within(len..self.pending_len, 0);
        self.pending_len -= len;
        self.page = page.page;
        page.more = !self.input_done || self.pending_len > 0;
        self.has_more = page.more;
        self.need_page = false;
        sink.publish_text(&page);
    }

    fn split_point(&self) -> usize {
        let bytes = &self.pending[..self.pending_len];
        let breaks = self.count_breaks();
        if breaks >= PAGE_MAX_LINES {
            let mut seen = 0usize;
            for (index, &byte) in bytes.iter().enumerate() {
                if byte == b'\n' {
                    seen += 1;
                    if seen == PAGE_MAX_LINES {
                        return index + 1;
                    }
                }
            }
        }
        if bytes.len() > PAGE_TARGET_BYTES {
            if let Some(position) = bytes[..PAGE_TARGET_BYTES]
                .iter()
                .rposition(|&byte| byte == b'\n')
                && position + 1 >= PAGE_TARGET_BYTES / 4
            {
                return position + 1;
            }
            return boundary_back(bytes, PAGE_TARGET_BYTES);
        }
        if bytes.len() == PAGE_TARGET_BYTES && !self.input_done {
            if let Some(position) = bytes[..PAGE_TARGET_BYTES]
                .iter()
                .rposition(|&byte| byte == b'\n')
                && position + 1 >= PAGE_TARGET_BYTES / 4
            {
                return position + 1;
            }
            return boundary_back(bytes, PAGE_TARGET_BYTES);
        }
        if bytes.len() >= PAGE_TARGET_BYTES && self.input_done {
            return boundary_back(bytes, PAGE_TARGET_BYTES);
        }
        bytes.len()
    }
}

fn boundary_back(bytes: &[u8], mut at: usize) -> usize {
    at = at.min(bytes.len());
    while at > 0 && at < bytes.len() && (bytes[at] & 0xC0) == 0x80 {
        at -= 1;
    }
    at.max(1).min(bytes.len().max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::feature::media::reader::MEDIA_CHUNK_BYTES;
    use crate::runtime::feature::storage::SharedStorage;
    use crate::shared::model::FilePath;
    use crate::shared::text::TEXT_MAX_BYTES;
    use alloc::rc::Rc;
    use alloc::vec::Vec;
    use core::cell::RefCell;
    use iot_core::drivers::storage::{MemoryStorage, Storage};

    struct Capture {
        pages: Vec<TextPageData>,
    }

    impl MediaSink for Capture {
        fn open(&mut self, _: LocalMediaKind) -> Result<(), LocalMediaError> {
            Ok(())
        }
        fn pcm(&mut self, _: &[i16]) -> Result<(), LocalMediaError> {
            Ok(())
        }
        fn publish_text(&mut self, page: &TextPageData) {
            self.pages.push(*page);
        }
        fn close(&mut self) {}
    }

    struct Fixture {
        session: StoredSession,
        reader: MediaReader,
        sink: Capture,
    }

    fn fixture(data: Vec<u8>) -> Fixture {
        let mut memory = MemoryStorage::new(1 << 20);
        memory.write("doc.txt", 0, &data).expect("fixture written");
        let storage = SharedStorage::new(alloc::boxed::Box::new(memory));
        let path = FilePath::parse("doc.txt").expect("path");
        let mut reader = MediaReader::new(storage, path);
        let mut codec = StoredCodec;
        let session = codec
            .open(LocalMediaKind::Text, "doc.txt", &mut reader)
            .expect("text opens");
        Fixture {
            session,
            reader,
            sink: Capture { pages: Vec::new() },
        }
    }

    fn read_page(fixture: &mut Fixture) -> TextPageData {
        for _ in 0..64 {
            let step = fixture.session.step(&mut fixture.reader, &mut fixture.sink);
            assert!(matches!(step, SessionStep::Working));
            if let Some(page) = fixture.sink.pages.pop() {
                return page;
            }
        }
        panic!("no page produced");
    }

    fn all_pages(fixture: &mut Fixture) -> Vec<TextPageData> {
        let mut pages = Vec::new();
        let mut page = read_page(fixture);
        loop {
            let more = page.more;
            pages.push(page);
            if !more {
                break;
            }
            fixture.session.next();
            page = read_page(fixture);
        }
        pages
    }

    fn collect(pages: &[TextPageData]) -> Vec<u8> {
        pages
            .iter()
            .flat_map(|page| page.bytes().to_vec())
            .collect()
    }

    #[test]
    fn a_short_file_is_one_page_with_no_more_and_utf8_split_across_chunks() {
        let text = "你好，世界\nsecond line";
        let mut fixture = fixture(text.as_bytes().to_vec());
        let page = read_page(&mut fixture);
        assert_eq!(page.page, 1);
        assert_eq!(page.bytes(), text.as_bytes());
        assert!(!page.more);
        assert!(!page.limited);
        assert!(!fixture.session.wants_step());
    }

    #[test]
    fn bom_crlf_and_invalid_bytes_are_normalized_across_pages() {
        let mut data = alloc::vec![0xEF, 0xBB, 0xBF];
        data.extend_from_slice(b"a\r");
        data.extend_from_slice(b"\nb\rc\n");
        data.extend_from_slice(b"bad\xFFbyte");
        let mut fixture = fixture(data);
        let pages = all_pages(&mut fixture);
        assert_eq!(collect(&pages), b"a\nb\nc\nbad\xEF\xBF\xBDbyte");
    }

    #[test]
    fn a_long_document_pages_on_lines_and_preserves_every_byte() {
        let mut data = Vec::new();
        for index in 0..80 {
            let line = format!("line {index:02} 中文内容示例\n");
            data.extend_from_slice(line.as_bytes());
        }
        let expected = data.clone();
        let mut fixture = fixture(data);
        let pages = all_pages(&mut fixture);
        assert!(pages.len() > 1);
        assert_eq!(collect(&pages), expected);
        for page in &pages {
            assert!(page.len as usize <= TEXT_WINDOW_BYTES);
            assert!(page.bytes().len() <= PAGE_TARGET_BYTES + 64);
        }
    }

    #[test]
    fn an_empty_file_still_publishes_one_empty_page() {
        let mut fixture = fixture(Vec::new());
        let page = read_page(&mut fixture);
        assert_eq!(page.page, 1);
        assert_eq!(page.bytes(), b"");
        assert!(!page.more);
        assert!(!page.limited);
    }

    #[test]
    fn a_file_over_the_limit_is_marked_limited_and_stops_reading() {
        let mut data = alloc::vec![b'a'; TEXT_MAX_BYTES + 200];
        data[0] = b'z';
        let mut fixture = fixture(data);
        let pages = all_pages(&mut fixture);
        let total: usize = pages.iter().map(|page| page.bytes().len()).sum();
        assert_eq!(total, TEXT_MAX_BYTES);
        assert!(pages.last().expect("pages").limited);
        assert!(!pages[0].limited, "earlier pages predate the limit probe");
        assert_eq!(collect(&pages)[0], b'z');
    }

    #[test]
    fn a_reader_larger_than_one_media_chunk_never_returns_more_than_a_page() {
        let data = alloc::vec![b'x'; MEDIA_CHUNK_BYTES * 3];
        let mut fixture = fixture(data);
        let page = read_page(&mut fixture);
        assert!(page.bytes().len() <= PAGE_TARGET_BYTES);
        assert!(page.more);
    }

    const WAV_FIXTURE: &[u8] = include_bytes!("../../../../../core/tests/data/t.wav");
    const OPUS_FIXTURE: &[u8] = include_bytes!("../../../../../core/tests/data/t16.opus");

    #[derive(Default)]
    struct SpeakerLog {
        pcm: Vec<i16>,
        queued: usize,
        capacity: usize,
        opened: u32,
        closed: u32,
    }

    struct SpeakerSink {
        log: Rc<RefCell<SpeakerLog>>,
        drain: bool,
    }

    impl SpeakerSink {
        fn new(log: Rc<RefCell<SpeakerLog>>, drain: bool) -> Self {
            Self { log, drain }
        }
    }

    impl MediaSink for SpeakerSink {
        fn open(&mut self, kind: LocalMediaKind) -> Result<(), LocalMediaError> {
            assert_eq!(kind, LocalMediaKind::Music);
            self.log.borrow_mut().opened += 1;
            Ok(())
        }

        fn room(&self) -> usize {
            if self.drain {
                return usize::MAX;
            }
            let log = self.log.borrow();
            log.capacity.saturating_sub(log.queued)
        }

        fn pending(&self) -> usize {
            if self.drain {
                0
            } else {
                self.log.borrow().queued
            }
        }

        fn pcm(&mut self, samples: &[i16]) -> Result<(), LocalMediaError> {
            let mut log = self.log.borrow_mut();
            if !self.drain {
                if samples.len() > log.capacity.saturating_sub(log.queued) {
                    return Err(LocalMediaError::Busy);
                }
                log.queued += samples.len();
            }
            log.pcm.extend_from_slice(samples);
            Ok(())
        }

        fn close(&mut self) {
            self.log.borrow_mut().closed += 1;
        }
    }

    fn music_storage(bytes: &[u8]) -> (SharedStorage, FilePath) {
        let mut memory = MemoryStorage::new(1 << 20);
        memory.mkdir("music").expect("fixture dir");
        memory.write("music/track", 0, bytes).expect("fixture file");
        let path = FilePath::parse("music/track").expect("path");
        (SharedStorage::new(Box::new(memory)), path)
    }

    fn play_through_engine(bytes: &[u8]) -> (SpeakerLog, bool) {
        use crate::runtime::feature::media::MediaEngine;
        use crate::shared::intent::MediaIntent;
        use crate::shared::model::MediaCommand;
        let (storage, path) = music_storage(bytes);
        let log = Rc::new(RefCell::new(SpeakerLog {
            capacity: usize::MAX,
            ..SpeakerLog::default()
        }));
        let mut engine = MediaEngine::new(
            StoredCodec,
            SpeakerSink::new(Rc::clone(&log), true),
            storage,
            None,
        );
        assert!(matches!(
            engine.command(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path,
                generation: 1,
            }),
            Some(MediaIntent::Started { .. })
        ));
        let mut finished = false;
        for _ in 0..10_000 {
            match engine.step() {
                Some(MediaIntent::Finished { .. }) => {
                    finished = true;
                    break;
                }
                Some(other) => panic!("unexpected report {other:?}"),
                None => {}
            }
        }
        assert!(!engine.is_active());
        let log = core::mem::take(&mut *log.borrow_mut());
        (log, finished)
    }

    #[test]
    fn music_plays_real_wav_and_opus_fixtures_through_the_engine() {
        for (bytes, expected) in [(WAV_FIXTURE, 1280usize), (OPUS_FIXTURE, 1280usize)] {
            let (log, finished) = play_through_engine(bytes);
            assert!(finished, "the session must report a natural finish");
            assert_eq!(log.opened, 1);
            assert_eq!(log.closed, 1);
            assert_eq!(log.pcm.len(), expected);
            assert!(log.pcm.iter().any(|&sample| sample != 0));
        }
    }

    fn wav_mono_16k(samples: usize) -> Vec<u8> {
        let data_len = samples * 2;
        let mut bytes = Vec::with_capacity(44 + data_len);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&16_000u32.to_le_bytes());
        bytes.extend_from_slice(&32_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
        for index in 0..samples {
            let sample = ((index % 200) as i16 - 100) * 100;
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn music_prefill_paces_on_room_and_waits_for_the_queue_to_drain() {
        let track = wav_mono_16k(24_000);
        let (storage, path) = music_storage(&track);
        let mut reader = MediaReader::new(storage, path);
        let mut codec = StoredCodec;
        let StoredSession::Music(mut session) = codec
            .open(LocalMediaKind::Music, "music/track", &mut reader)
            .expect("music opens")
        else {
            panic!("expected a music session");
        };
        let log = Rc::new(RefCell::new(SpeakerLog {
            capacity: 64,
            ..SpeakerLog::default()
        }));
        let mut sink = SpeakerSink::new(Rc::clone(&log), false);

        assert!(matches!(
            session.step(&mut reader, &mut sink),
            SessionStep::Working
        ));
        assert_eq!(log.borrow().pcm.len(), 64, "room caps one step's pushes");

        log.borrow_mut().capacity = 8192;
        for _ in 0..100 {
            if log.borrow().pcm.len() >= MUSIC_PREFILL_SAMPLES {
                break;
            }
            assert!(matches!(
                session.step(&mut reader, &mut sink),
                SessionStep::Working
            ));
        }
        assert_eq!(log.borrow().pcm.len(), MUSIC_PREFILL_SAMPLES);
        let before = log.borrow().pcm.len();
        for _ in 0..8 {
            assert!(matches!(
                session.step(&mut reader, &mut sink),
                SessionStep::Working
            ));
        }
        assert_eq!(log.borrow().pcm.len(), before);

        for _ in 0..64 {
            log.borrow_mut().queued = 0;
            if matches!(session.step(&mut reader, &mut sink), SessionStep::Finished) {
                break;
            }
        }
        assert_eq!(log.borrow().pcm.len(), 24_000);
        assert!(matches!(
            session.step(&mut reader, &mut sink),
            SessionStep::Finished
        ));
    }

    #[test]
    fn music_rejects_empty_and_truncated_files() {
        let (storage, path) = music_storage(&[]);
        let mut reader = MediaReader::new(storage, path);
        assert_eq!(
            StoredCodec
                .open(LocalMediaKind::Music, "music/track", &mut reader)
                .err(),
            Some(LocalMediaError::Unsupported)
        );

        for bytes in [&WAV_FIXTURE[..20], &OPUS_FIXTURE[..100]] {
            let (storage, path) = music_storage(bytes);
            let mut reader = MediaReader::new(storage, path);
            let mut codec = StoredCodec;
            let StoredSession::Music(mut session) = codec
                .open(LocalMediaKind::Music, "music/track", &mut reader)
                .expect("sniffs as a known container")
            else {
                panic!("expected a music session");
            };
            let log = Rc::new(RefCell::new(SpeakerLog {
                capacity: 4096,
                ..SpeakerLog::default()
            }));
            let mut sink = SpeakerSink::new(log, false);
            let mut failed = None;
            for _ in 0..256 {
                match session.step(&mut reader, &mut sink) {
                    SessionStep::Failed(error) => {
                        failed = Some(error);
                        break;
                    }
                    SessionStep::Finished => panic!("truncated input must not finish"),
                    SessionStep::Working => {}
                }
            }
            assert_eq!(failed, Some(LocalMediaError::Decode));
        }
    }
}
