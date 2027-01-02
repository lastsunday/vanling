//! Bounded UTF-8 document vocabulary shared by the text page and the media worker: one page
//! window, its file metadata, and the streaming decoder that turns storage bytes into
//! normalized text without holding a whole file in memory.

/// Largest page window a text page shows at once; it holds the default specimen whole.
pub const TEXT_WINDOW_BYTES: usize = 1024;
/// Largest source file prefix the reader accepts before marking the page limited.
pub const TEXT_MAX_BYTES: usize = 64 * 1024;

const REPLACEMENT: [u8; 3] = [0xEF, 0xBF, 0xBD];

/// One page of a file-backed document, or the cleared state when `file` is false.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPageData {
    pub file: bool,
    pub page: u16,
    pub more: bool,
    pub limited: bool,
    pub len: u16,
    pub window: [u8; TEXT_WINDOW_BYTES],
}

impl Default for TextPageData {
    fn default() -> Self {
        Self {
            file: false,
            page: 0,
            more: false,
            limited: false,
            len: 0,
            window: [0; TEXT_WINDOW_BYTES],
        }
    }
}

impl TextPageData {
    pub fn bytes(&self) -> &[u8] {
        let len = usize::from(self.len).min(TEXT_WINDOW_BYTES);
        &self.window[..len]
    }

    pub fn cleared() -> Self {
        Self::default()
    }
}

/// Streaming UTF-8 normalizer: strips one leading BOM, converts CRLF and CR to LF, replaces
/// invalid sequences with U+FFFD, and carries incomplete input across chunk boundaries.
pub struct TextDecoder {
    bom: [u8; 3],
    bom_len: u8,
    bom_done: bool,
    utf8: [u8; 4],
    utf8_len: u8,
    expect: u8,
    skip_lf: bool,
}

impl Default for TextDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl TextDecoder {
    pub const fn new() -> Self {
        Self {
            bom: [0; 3],
            bom_len: 0,
            bom_done: false,
            utf8: [0; 4],
            utf8_len: 0,
            expect: 0,
            skip_lf: false,
        }
    }

    /// Decodes one chunk; `out` must hold at least `input.len() * 3 + 16` bytes.
    pub fn decode(&mut self, input: &[u8], out: &mut [u8]) -> usize {
        let mut n = 0usize;
        for &byte in input {
            if !self.bom_done {
                let index = usize::from(self.bom_len);
                if byte == [0xEF, 0xBB, 0xBF][index] {
                    self.bom[index] = byte;
                    self.bom_len += 1;
                    if self.bom_len == 3 {
                        self.bom_done = true;
                        self.bom_len = 0;
                    }
                    continue;
                }
                let pending = usize::from(self.bom_len);
                self.bom_done = true;
                self.bom_len = 0;
                for i in 0..pending {
                    let prefix = self.bom[i];
                    self.feed(prefix, out, &mut n);
                }
            }
            self.feed(byte, out, &mut n);
        }
        n
    }

    /// Flushes any incomplete trailing input as replacement text.
    pub fn finish(&mut self, out: &mut [u8]) -> usize {
        let mut n = 0usize;
        if !self.bom_done {
            let pending = usize::from(self.bom_len);
            self.bom_done = true;
            self.bom_len = 0;
            for i in 0..pending {
                let prefix = self.bom[i];
                self.feed(prefix, out, &mut n);
            }
        }
        if self.utf8_len > 0 {
            self.write(out, &mut n, &REPLACEMENT);
            self.utf8_len = 0;
            self.expect = 0;
        }
        self.skip_lf = false;
        n
    }

    fn feed(&mut self, byte: u8, out: &mut [u8], n: &mut usize) {
        if self.skip_lf {
            self.skip_lf = false;
            if byte == b'\n' {
                return;
            }
        }
        if byte == b'\r' {
            self.write(out, n, b"\n");
            self.skip_lf = true;
            return;
        }
        if self.utf8_len == 0 {
            match byte {
                0x00..=0x7F => self.write(out, n, &[byte]),
                0xC2..=0xDF => self.start(byte, 2),
                0xE0..=0xEF => self.start(byte, 3),
                0xF0..=0xF4 => self.start(byte, 4),
                _ => self.write(out, n, &REPLACEMENT),
            }
            return;
        }
        if (0x80..=0xBF).contains(&byte) {
            self.utf8[usize::from(self.utf8_len)] = byte;
            self.utf8_len += 1;
            if self.utf8_len == self.expect {
                let len = usize::from(self.utf8_len);
                if core::str::from_utf8(&self.utf8[..len]).is_ok() {
                    let bytes = self.utf8;
                    self.write(out, n, &bytes[..len]);
                } else {
                    self.write(out, n, &REPLACEMENT);
                }
                self.utf8_len = 0;
                self.expect = 0;
            }
            return;
        }
        self.write(out, n, &REPLACEMENT);
        self.utf8_len = 0;
        self.expect = 0;
        self.feed(byte, out, n);
    }

    fn start(&mut self, byte: u8, expect: u8) {
        self.utf8[0] = byte;
        self.utf8[1] = 0;
        self.utf8[2] = 0;
        self.utf8[3] = 0;
        self.utf8_len = 1;
        self.expect = expect;
    }

    fn write(&self, out: &mut [u8], n: &mut usize, bytes: &[u8]) {
        let start = *n;
        let end = start + bytes.len();
        debug_assert!(end <= out.len());
        if end <= out.len() {
            out[start..end].copy_from_slice(bytes);
            *n = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks(parts: &[&[u8]]) -> (Vec<u8>, usize) {
        let mut decoder = TextDecoder::new();
        let mut out = Vec::new();
        let mut scratch = [0u8; 64];
        for part in parts {
            let n = decoder.decode(part, &mut scratch);
            out.extend_from_slice(&scratch[..n]);
        }
        let n = decoder.finish(&mut scratch);
        let flushed = n;
        out.extend_from_slice(&scratch[..n]);
        (out, flushed)
    }

    #[test]
    fn bom_is_stripped_only_at_the_start_of_the_stream() {
        let (out, _) = chunks(&[b"\xEF", b"\xBB\xBFhello \xEF\xBB\xBF"]);
        assert_eq!(out, b"hello \xEF\xBB\xBF");
    }

    #[test]
    fn a_partial_bom_prefix_is_not_dropped() {
        let (out, _) = chunks(&[b"\xEF\xBBx"]);
        assert_eq!(out, "\u{FFFD}x".as_bytes());
    }

    #[test]
    fn crlf_and_cr_normalize_to_lf_across_chunks() {
        let (out, _) = chunks(&[b"a\r", b"\nb\rc"]);
        assert_eq!(out, b"a\nb\nc");
    }

    #[test]
    fn utf8_scalars_survive_split_chunks() {
        for text in ["é", "中", "😀"] {
            let bytes = text.as_bytes();
            for split in 1..bytes.len() {
                let (out, _) = chunks(&[&bytes[..split], &bytes[split..]]);
                assert_eq!(out, text.as_bytes(), "split {split} of {text}");
            }
        }
    }

    #[test]
    fn invalid_sequences_become_replacement_characters() {
        let (out, _) = chunks(&[b"a\xFFb\xE0\x80\x80c"]);
        assert_eq!(out, "a\u{FFFD}b\u{FFFD}c".as_bytes());
        let (out, _) = chunks(&[b"x\xE4\xB8"]);
        assert_eq!(out, "x\u{FFFD}".as_bytes());
    }

    #[test]
    fn an_empty_stream_flushes_nothing() {
        let (out, flushed) = chunks(&[]);
        assert!(out.is_empty());
        assert_eq!(flushed, 0);
    }

    #[test]
    fn a_bad_continuation_keeps_the_bytes_that_follow() {
        let (out, _) = chunks(&[b"\xE4A", b"\xF0\x9F\x98", b"B"]);
        assert_eq!(out, "\u{FFFD}A\u{FFFD}B".as_bytes());
    }
}
