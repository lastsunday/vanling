//! Fixed-size line ring between the `log` sink and the storage drainer.
//!
//! `Log::log` only formats into the ring; the coordinator drains complete lines later. When
//! the ring is full the oldest complete lines are dropped so the newest evidence survives,
//! and [`LineRing::dropped_bytes`] keeps the loss visible.

/// A source the system log writer drains; the chip owns the static ring behind it.
pub trait LogSource {
    /// Removes up to `out.len()` oldest bytes and returns how many were written.
    fn drain(&self, out: &mut [u8]) -> usize;
}

/// Drain handle injected from the board, so the app drains a static ring without naming the chip.
#[derive(Clone, Copy)]
pub struct LogDrain {
    source: &'static dyn LogSource,
}

impl LogDrain {
    pub const fn new(source: &'static dyn LogSource) -> Self {
        Self { source }
    }

    /// Removes up to `out.len()` oldest bytes and returns how many were written.
    pub fn drain(&self, out: &mut [u8]) -> usize {
        self.source.drain(out)
    }
}

/// A single-producer, single-consumer byte ring that drops whole oldest lines on overflow.
pub struct LineRing<const N: usize> {
    bytes: [u8; N],
    start: usize,
    len: usize,
    dropped: u32,
}

impl<const N: usize> LineRing<N> {
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            start: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn dropped_bytes(&self) -> u32 {
        self.dropped
    }

    /// Appends one complete line, dropping the oldest complete lines if it does not fit.
    pub fn push(&mut self, line: &[u8]) {
        if line.is_empty() {
            return;
        }
        if line.len() > N {
            self.dropped = self
                .dropped
                .saturating_add(self.len as u32)
                .saturating_add(line.len() as u32);
            self.start = 0;
            self.len = 0;
            return;
        }
        if self.len + line.len() > N {
            let need = self.len + line.len() - N;
            let drop = self.first_line_after(need);
            self.drain_prefix(drop);
            if self.len + line.len() > N {
                let extra = self.len + line.len() - N;
                self.drain_prefix(extra);
            }
        }
        if self.start + self.len + line.len() > N {
            self.bytes.copy_within(self.start..self.start + self.len, 0);
            self.start = 0;
        }
        let at = self.start + self.len;
        self.bytes[at..at + line.len()].copy_from_slice(line);
        self.len += line.len();
    }

    /// Removes up to `out.len()` oldest bytes and returns how many were written.
    pub fn drain(&mut self, out: &mut [u8]) -> usize {
        let count = out.len().min(self.len);
        if count == 0 {
            return 0;
        }
        out[..count].copy_from_slice(&self.bytes[self.start..self.start + count]);
        self.start += count;
        self.len -= count;
        if self.len == 0 {
            self.start = 0;
        }
        count
    }

    fn first_line_after(&self, need: usize) -> usize {
        let slice = &self.bytes[self.start..self.start + self.len];
        let from = need.saturating_sub(1).min(slice.len());
        match slice[from..].iter().position(|&byte| byte == b'\n') {
            Some(offset) => from + offset + 1,
            None => self.len,
        }
    }

    fn drain_prefix(&mut self, count: usize) {
        let count = count.min(self.len);
        self.start += count;
        self.len -= count;
        self.dropped = self.dropped.saturating_add(count as u32);
        if self.len == 0 {
            self.start = 0;
        }
    }
}

impl<const N: usize> Default for LineRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_empty_ring_drains_nothing() {
        let mut ring: LineRing<16> = LineRing::new();
        let mut out = [0u8; 4];
        assert_eq!(ring.drain(&mut out), 0);
        assert_eq!(ring.dropped_bytes(), 0);
    }

    #[test]
    fn lines_drain_in_order_and_partial_drains_continue() {
        let mut ring: LineRing<16> = LineRing::new();
        ring.push(b"aa\n");
        ring.push(b"bb\n");
        let mut first = [0u8; 3];
        assert_eq!(ring.drain(&mut first), 3);
        assert_eq!(&first, b"aa\n");
        let mut rest = [0u8; 8];
        assert_eq!(ring.drain(&mut rest), 3);
        assert_eq!(&rest[..3], b"bb\n");
        assert!(ring.is_empty());
    }

    #[test]
    fn overflow_drops_whole_oldest_lines_and_counts_the_loss() {
        let mut ring: LineRing<8> = LineRing::new();
        ring.push(b"aa\nbb\n");
        ring.push(b"cc\n");
        assert_eq!(ring.len(), 6);
        assert_eq!(ring.dropped_bytes(), 3);
        let mut out = [0u8; 8];
        let count = ring.drain(&mut out);
        assert_eq!(&out[..count], b"bb\ncc\n");
    }

    #[test]
    fn an_oversized_line_is_dropped_without_corrupting_the_ring() {
        let mut ring: LineRing<4> = LineRing::new();
        ring.push(b"too-long\n");
        assert!(ring.is_empty());
        assert_eq!(ring.dropped_bytes(), 9);
    }
}
