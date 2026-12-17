use alloc::vec::Vec;

/// One note as the synthesiser reads it: its frequency, how long it lasts, and the ramp
/// each end gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    pub hz: u16,
    pub ms: u16,
    pub ramp_ms: u16,
}

/// Longest ramp a note gets, so a long note does not spend most of its length fading.
pub const RAMP_MAX_MS: u16 = 40;

/// The ramp a parsed note gets at each end: a quarter of its length, capped.
pub const fn ramp_of(ms: u16) -> u16 {
    let quarter = ms / 4;
    if quarter > RAMP_MAX_MS {
        RAMP_MAX_MS
    } else {
        quarter
    }
}

const DEFAULT_US_PER_QUARTER: u32 = 500_000;

const A4_HZ: f64 = 440.0;
const A4_NOTE: i32 = 69;

fn hz_of(note: u8) -> u16 {
    let hz = A4_HZ * libm::pow(2.0, f64::from(i32::from(note) - A4_NOTE) / 12.0);
    (hz + 0.5).clamp(1.0, f64::from(u16::MAX)) as u16
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    fn done(&self) -> bool {
        self.bytes.is_empty()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.bytes.len() < n {
            return None;
        }
        let (head, tail) = self.bytes.split_at(n);
        self.bytes = tail;
        Some(head)
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn expect(&mut self, tag: &[u8; 4]) -> Option<()> {
        if self.take(4)? == tag { Some(()) } else { None }
    }

    // VLQ: seven bits per byte, high bit continues; four bytes is the format's maximum.
    fn vlq(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self.take(1)?[0];
            value = (value << 7) | u32::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
}

struct Sounding {
    start: u32,
    note: u8,
    length: u32,
}

struct Tempo {
    tick: u32,
    us_per_quarter: u32,
}

struct Score {
    notes: Vec<Sounding>,
    tempos: Vec<Tempo>,
}

impl Score {
    fn ms_of(tempos: &[Tempo], tick: u32, ticks: u32, division: u32) -> u32 {
        let us_per_quarter = tempos
            .iter()
            .rev()
            .find(|tempo| tempo.tick <= tick)
            .map_or(DEFAULT_US_PER_QUARTER, |tempo| tempo.us_per_quarter);
        ticks.saturating_mul(us_per_quarter) / division / 1_000
    }

    fn read_track(&mut self, track: &mut Reader<'_>, base: u32) -> Option<u32> {
        let mut tick = 0u32;
        let mut running = 0u8;
        let mut open: Vec<(u8, u32)> = Vec::new();
        while !track.done() {
            tick = tick.saturating_add(track.vlq()?);
            let mut status = track.take(1)?[0];
            if status < 0x80 {
                if running == 0 {
                    return None;
                }
                status = running;
            }
            match status & 0xf0 {
                0x80 | 0x90 => {
                    let note = track.take(1)?[0];
                    let velocity = track.take(1)?[0];
                    running = status;
                    if status & 0xf0 == 0x90 && velocity != 0 {
                        open.push((note, tick));
                    } else if let Some(index) = open.iter().position(|&(n, _)| n == note) {
                        let (_, start) = open.remove(index);
                        self.notes.push(Sounding {
                            start,
                            note,
                            length: tick.saturating_sub(start),
                        });
                    }
                }
                0xa0 | 0xb0 | 0xe0 => {
                    running = status;
                    track.take(2)?;
                }
                0xc0 | 0xd0 => {
                    running = status;
                    track.take(1)?;
                }
                0xf0 => {
                    running = 0;
                    match status {
                        0xff => {
                            let kind = track.take(1)?[0];
                            let len = track.vlq()? as usize;
                            let data = track.take(len)?;
                            if kind == TEMPO_META && data.len() == 3 {
                                let us = (u32::from(data[0]) << 16)
                                    | (u32::from(data[1]) << 8)
                                    | u32::from(data[2]);
                                self.tempos.push(Tempo {
                                    tick: base.saturating_add(tick),
                                    us_per_quarter: us.max(1),
                                });
                            }
                        }
                        _ => {
                            let len = track.vlq()? as usize;
                            track.take(len)?;
                        }
                    }
                }
                _ => return None,
            }
        }
        Some(tick)
    }

    fn into_notes(self, division: u32) -> Vec<Note> {
        let Self {
            notes: mut sounded,
            tempos,
        } = self;
        sounded.sort_by_key(|note| note.start);
        let mut notes = Vec::with_capacity(sounded.len() * 2);
        let mut cursor = 0u32;
        for note in sounded {
            if note.start > cursor {
                let rest = Self::ms_of(&tempos, cursor, note.start - cursor, division);
                push_rest(&mut notes, rest);
            }
            let ms = Self::ms_of(&tempos, note.start, note.length, division);
            push_note(&mut notes, hz_of(note.note), ms);
            cursor = note.start.saturating_add(note.length);
        }
        notes
    }
}

const TEMPO_META: u8 = 0x51;

fn push_rest(notes: &mut Vec<Note>, ms: u32) {
    if ms != 0 {
        notes.push(Note {
            hz: 0,
            ms: to_ms(ms),
            ramp_ms: 0,
        });
    }
}

fn push_note(notes: &mut Vec<Note>, hz: u16, ms: u32) {
    let ms = to_ms(ms);
    if ms != 0 {
        notes.push(Note {
            hz,
            ms,
            ramp_ms: ramp_of(ms),
        });
    }
}

fn to_ms(ms: u32) -> u16 {
    u16::try_from(ms).unwrap_or(u16::MAX)
}

/// Parses a Standard MIDI File on the cooperative side and hands the allocator-free
/// synthesiser a finished table. Tracks concatenate in file order.
pub fn from_midi(bytes: &[u8]) -> Option<Vec<Note>> {
    let mut reader = Reader::new(bytes);
    reader.expect(b"MThd")?;
    if reader.u32()? != 6 {
        return None;
    }
    reader.u16()?;
    reader.u16()?;
    let division = u32::from(reader.u16()?);
    if division == 0 {
        return None;
    }

    let mut score = Score {
        notes: Vec::new(),
        tempos: Vec::new(),
    };
    let mut base = 0u32;
    while !reader.done() {
        let tag = reader.take(4)?;
        let len = reader.u32()? as usize;
        let body = reader.take(len)?;
        if tag != *b"MTrk" {
            continue;
        }
        let mut track = Reader::new(body);
        let spanned = score.read_track(&mut track, base)?;
        base = base.saturating_add(spanned);
    }
    Some(score.into_notes(division))
}
