//! MJPEG bare frame sequences: SOI→EOI concatenated JPEG frames at the panel's one geometry.
//! The scanner consumes arbitrary chunks and keeps its marker state across chunk boundaries;
//! the decoder writes RGB888 into the shared workspace and publishes RGB565 into the video
//! double buffer.

use alloc::boxed::Box;

use crate::drivers::media::{
    LOCAL_VIDEO_HEIGHT, LOCAL_VIDEO_RGB_BYTES, LOCAL_VIDEO_WIDTH, REMOTE_JPEG_MAX,
};
use iot_ui_core::shared::model::LocalMediaError;

/// One scanner step: bytes consumed from the input and the completed frame length, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanOutcome {
    pub consumed: usize,
    pub frame_len: Option<usize>,
}

/// Streaming SOI/EOI scanner over a bare MJPEG sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MjpegScanner {
    in_frame: bool,
    prev_ff: bool,
    len: usize,
    frames: u32,
    saw_input: bool,
}

impl MjpegScanner {
    pub const fn new() -> Self {
        Self {
            in_frame: false,
            prev_ff: false,
            len: 0,
            frames: 0,
            saw_input: false,
        }
    }

    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Feeds input from the start of a chunk; stops at the first complete frame and leaves the
    /// remaining bytes for the next call. A frame over the output buffer is `TooLarge`.
    pub fn scan(&mut self, input: &[u8], frame: &mut [u8]) -> Result<ScanOutcome, LocalMediaError> {
        let mut consumed = 0usize;
        while consumed < input.len() {
            let byte = input[consumed];
            consumed += 1;
            self.saw_input = true;
            if !self.in_frame {
                if self.prev_ff && byte == 0xD8 {
                    self.in_frame = true;
                    self.len = 0;
                    self.push(0xFF, frame)?;
                    self.push(0xD8, frame)?;
                    self.prev_ff = false;
                } else {
                    self.prev_ff = byte == 0xFF;
                }
                continue;
            }
            let eoi = self.prev_ff && byte == 0xD9;
            self.push(byte, frame)?;
            if eoi {
                self.in_frame = false;
                self.prev_ff = false;
                self.frames = self.frames.wrapping_add(1);
                return Ok(ScanOutcome {
                    consumed,
                    frame_len: Some(self.len),
                });
            }
            self.prev_ff = byte == 0xFF;
        }
        Ok(ScanOutcome {
            consumed,
            frame_len: None,
        })
    }

    fn push(&mut self, byte: u8, frame: &mut [u8]) -> Result<(), LocalMediaError> {
        if self.len >= frame.len() || self.len >= REMOTE_JPEG_MAX {
            return Err(LocalMediaError::TooLarge);
        }
        frame[self.len] = byte;
        self.len += 1;
        Ok(())
    }

    /// Checks clean EOF: a partial frame, truncated SOI or a file with no frame is an error.
    pub fn finish(&self) -> Result<(), LocalMediaError> {
        if self.in_frame || self.prev_ff {
            return Err(LocalMediaError::Decode);
        }
        if self.frames == 0 || !self.saw_input {
            return Err(LocalMediaError::Unsupported);
        }
        Ok(())
    }
}

/// Decodes one JSON frame at exactly 320×240 into the shared RGB888 workspace. A decode
/// failure is `Decode`; a well-formed picture at any other geometry is `Unsupported`.
pub fn decode_frame(jpeg: &[u8], rgb: &mut [u8]) -> Result<(), LocalMediaError> {
    if jpeg.len() > REMOTE_JPEG_MAX {
        return Err(LocalMediaError::TooLarge);
    }
    if rgb.len() < LOCAL_VIDEO_RGB_BYTES {
        return Err(LocalMediaError::Decode);
    }
    let mut decoder = Box::new(zune_jpeg::JpegDecoder::new(
        zune_jpeg::zune_core::bytestream::ZCursor::new(jpeg),
    ));
    if decoder.decode_headers().is_err() {
        return Err(LocalMediaError::Decode);
    }
    let Some(info) = decoder.info() else {
        return Err(LocalMediaError::Decode);
    };
    if usize::from(info.width) != LOCAL_VIDEO_WIDTH
        || usize::from(info.height) != LOCAL_VIDEO_HEIGHT
    {
        return Err(LocalMediaError::Unsupported);
    }
    if decoder
        .decode_into(&mut rgb[..LOCAL_VIDEO_RGB_BYTES])
        .is_err()
    {
        return Err(LocalMediaError::Decode);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::media::{
        self, LOCAL_VIDEO_BYTES, REMOTE_BYTES, REMOTE_JPEG_MAX, encode_jpeg565, rgb888_to_rgb565,
        video_close, video_generation, video_open, video_pin, video_publish_rgb888, video_ready,
    };
    use alloc::vec;
    use alloc::vec::Vec;
    use std::sync::Mutex;

    static VIDEO_LOCK: Mutex<()> = Mutex::new(());

    fn fixture_jpeg(width: usize, height: usize, color: u16) -> Vec<u8> {
        let mut src = vec![0u8; width * height * 2];
        let (lo, hi) = (color as u8, (color >> 8) as u8);
        for pixel in src.as_chunks_mut::<2>().0 {
            pixel[0] = hi;
            pixel[1] = lo;
        }
        let mut out = vec![0u8; 64 * 1024];
        let len = encode_jpeg565(&src, width, height, 1, 100, &mut out).expect("fixture encodes");
        out.truncate(len);
        out
    }

    fn scan_frames(file: &[u8], chunk: usize, frame: &mut [u8]) -> Vec<Vec<u8>> {
        let mut scanner = MjpegScanner::new();
        let mut frames = Vec::new();
        let mut offset = 0usize;
        let mut pos = 0usize;
        while offset < file.len() {
            let end = (offset + chunk).min(file.len());
            pos = pos.max(offset);
            while pos < end {
                let outcome = scanner.scan(&file[pos..end], frame).unwrap();
                pos += outcome.consumed;
                if let Some(len) = outcome.frame_len {
                    frames.push(frame[..len].to_vec());
                }
                if outcome.consumed == 0 {
                    break;
                }
            }
            offset = end;
        }
        scanner.finish().unwrap();
        frames
    }

    #[test]
    fn scans_concatenated_frames_across_every_chunk_boundary() {
        let _guard = VIDEO_LOCK.lock().unwrap();
        let first = fixture_jpeg(320, 240, 0xF800);
        let second = fixture_jpeg(320, 240, 0x001F);
        let mut file = Vec::new();
        file.extend_from_slice(&first);
        file.extend_from_slice(&second);
        let mut frame = vec![0u8; REMOTE_JPEG_MAX];
        for chunk in [1usize, 2, 3, 7, 13, 64, 4096, file.len()] {
            let frames = scan_frames(&file, chunk, &mut frame);
            assert_eq!(frames.len(), 2, "chunk {chunk}");
            assert_eq!(frames[0], first, "chunk {chunk}");
            assert_eq!(frames[1], second, "chunk {chunk}");
        }
    }

    #[test]
    fn rejects_missing_eoi_corrupt_and_unknown_input() {
        let mut frame = vec![0u8; REMOTE_JPEG_MAX];
        let mut scanner = MjpegScanner::new();
        assert_eq!(
            scanner
                .scan(&[0xFF, 0xD8, 0xFF, 0xE0], &mut frame)
                .unwrap()
                .frame_len,
            None
        );
        assert_eq!(scanner.finish(), Err(LocalMediaError::Decode));

        let mut scanner = MjpegScanner::new();
        assert_eq!(
            scanner.scan(b"not a jpeg", &mut frame).unwrap().frame_len,
            None
        );
        assert_eq!(scanner.finish(), Err(LocalMediaError::Unsupported));

        let scanner = MjpegScanner::new();
        assert_eq!(scanner.finish(), Err(LocalMediaError::Unsupported));

        let mut small = [0u8; 8];
        let mut scanner = MjpegScanner::new();
        assert_eq!(
            scanner.scan(&[0xFF, 0xD8, 0, 0, 0, 0, 0, 0, 0], &mut small),
            Err(LocalMediaError::TooLarge)
        );

        let corrupt = [0xFF, 0xD8, 0x12, 0x34, 0xFF, 0xD9];
        let mut rgb = vec![0u8; LOCAL_VIDEO_RGB_BYTES];
        assert_eq!(
            decode_frame(&corrupt, &mut rgb),
            Err(LocalMediaError::Decode)
        );
    }

    #[test]
    fn geometry_must_be_exactly_the_panel_size() {
        let mut rgb = vec![0u8; LOCAL_VIDEO_RGB_BYTES];
        let small = fixture_jpeg(160, 120, 0xF800);
        assert_eq!(
            decode_frame(&small, &mut rgb),
            Err(LocalMediaError::Unsupported)
        );
        let mut frame = vec![0u8; REMOTE_JPEG_MAX];
        let parsed = scan_frames(&small, 4096, &mut frame);
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            decode_frame(&parsed[0], &mut rgb),
            Err(LocalMediaError::Unsupported)
        );
    }

    #[test]
    fn decodes_into_rgb565_and_publishes_through_the_double_buffer() {
        let _guard = VIDEO_LOCK.lock().unwrap();
        let red = fixture_jpeg(320, 240, 0xF800);
        let blue = fixture_jpeg(320, 240, 0x001F);
        let mut rgb = vec![0u8; LOCAL_VIDEO_RGB_BYTES];
        decode_frame(&red, &mut rgb).unwrap();
        let mut pixels = vec![0u8; LOCAL_VIDEO_BYTES];
        assert!(rgb888_to_rgb565(&rgb, &mut pixels));
        let center = (120 * LOCAL_VIDEO_WIDTH + 160) * 2;
        let value = u16::from_be_bytes([pixels[center], pixels[center + 1]]);
        assert_eq!(value >> 11, 0x1F, "red channel");

        assert!(video_open());
        assert!(video_ready());
        assert!(video_publish_rgb888(&rgb));
        assert_eq!(video_generation(), 1);
        let pin = video_pin().expect("pin front frame");
        let first = pin.pixels().to_vec();
        let (pairs, _) = first.as_chunks::<2>();
        let pixel = u16::from_be_bytes([pairs[160 + 120 * 320][0], pairs[160 + 120 * 320][1]]);
        assert_eq!(pixel >> 11, 0x1F);

        decode_frame(&blue, &mut rgb).unwrap();
        assert!(
            video_ready(),
            "the back buffer is free while the front is pinned"
        );
        assert!(video_publish_rgb888(&rgb));
        assert_eq!(video_generation(), 2);
        assert!(
            !video_ready(),
            "the next publish would have to overwrite the pinned slot"
        );
        assert!(
            !video_publish_rgb888(&rgb),
            "both slots are held by the pinned front and the newest frame"
        );
        drop(pin);
        assert!(video_ready());
        assert!(video_publish_rgb888(&rgb), "unpinning frees the old front");

        video_close();
        assert!(!video_is_open_for_test());
        assert!(!video_ready(), "a closed store accepts nothing");
        let _ = REMOTE_BYTES;
    }

    fn video_is_open_for_test() -> bool {
        media::video_is_open()
    }
}
