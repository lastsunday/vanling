//! The pinyin table the panel types Chinese with: two candidate rails (simplified and
//! traditional) over the syllables the font can draw, plus the character maps the script key
//! applies to a whole field. `iot-tool pinyin` builds it; this side only reads.

mod table {
    pub const BYTES: &[u8] = include_bytes!("../../../assets/pinyin.bin");
}

/// Candidates one window of the strip holds.
pub const WINDOW: usize = 8;

/// Letters a composed syllable may hold.
pub const COMPOSE: usize = 6;

const MAGIC: &[u8; 4] = b"VLP3";
const HEADER: usize = 32;
const GROUP: usize = 18;

/// Which rail the strip reads and which way a field converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    #[default]
    Simplified,
    Traditional,
}

impl Script {
    pub const fn toggled(self) -> Self {
        match self {
            Self::Simplified => Self::Traditional,
            Self::Traditional => Self::Simplified,
        }
    }
}

/// One window of a syllable's candidates: `count` is the whole rail's run and `start` the first
/// index in `chars`; the two let a tap map its cell back to an absolute index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Candidates {
    pub count: u16,
    pub start: u16,
    /// Zero where the window has no candidate.
    pub chars: [u32; WINDOW],
}

/// The characters whose syllable starts with `prefix`, exact syllables first, from `start`.
/// An empty prefix matches nothing: the strip only appears once a letter has been typed.
pub fn lookup(prefix: &[u8], script: Script, start: u16) -> Candidates {
    let mut out = Candidates {
        start,
        ..Candidates::default()
    };
    if prefix.is_empty() || prefix.len() > COMPOSE || table::BYTES.len() < HEADER {
        return out;
    }
    if &table::BYTES[..4] != MAGIC {
        return out;
    }
    let groups = usize::from(le16(4));
    let groups_off = usize::from(le16(10));
    let chars_off = match script {
        Script::Simplified => le32(12),
        Script::Traditional => le32(16),
    } as usize;
    let skip = usize::from(start);
    let mut seen = 0usize;
    for exact in [true, false] {
        for group in 0..groups {
            let record = groups_off + group * GROUP;
            let key = key_at(record);
            let hit = if exact {
                key == prefix
            } else {
                key.len() > prefix.len() && key.starts_with(prefix)
            };
            if !hit {
                continue;
            }
            let (list_start, count) = match script {
                Script::Simplified => (le32(record) as usize, usize::from(le16(record + 4))),
                Script::Traditional => (le32(record + 6) as usize, usize::from(le16(record + 10))),
            };
            for index in 0..count {
                if seen >= skip && usize::from(out.count) < WINDOW {
                    out.chars[usize::from(out.count)] =
                        u32::from(le16(chars_off + (list_start + index) * 2));
                    out.count += 1;
                }
                seen += 1;
            }
        }
    }
    out.count = u16::try_from(seen).unwrap_or(u16::MAX);
    out
}

/// Rewrites a field's bytes to `script`, one character at a time. BMP forms are the same width
/// in UTF-8, so the buffer's length and every byte offset the field already holds stay put.
pub fn convert(bytes: &mut [u8], script: Script) {
    let mut at = 0usize;
    while at < bytes.len() {
        let width = utf8_width(bytes[at]);
        if width == 3
            && at + 3 <= bytes.len()
            && let Ok(text) = core::str::from_utf8(&bytes[at..at + 3])
            && let Some(ch) = text.chars().next()
            && let Some(to) = map(ch as u16, script)
        {
            let mut buf = [0u8; 4];
            let encoded = char::from_u32(u32::from(to))
                .unwrap_or(ch)
                .encode_utf8(&mut buf)
                .as_bytes();
            if encoded.len() == width {
                bytes[at..at + width].copy_from_slice(encoded);
            }
        }
        at += width.max(1);
    }
}

const fn utf8_width(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first < 0xE0 {
        2
    } else if first < 0xF0 {
        3
    } else {
        4
    }
}

fn map(from: u16, script: Script) -> Option<u16> {
    if table::BYTES.len() < HEADER || &table::BYTES[..4] != MAGIC {
        return None;
    }
    let st = usize::from(le16(24));
    let ts = usize::from(le16(26));
    let (offset, count) = match script {
        Script::Traditional => (0, st),
        Script::Simplified => (st * 4, ts),
    };
    let base = le32(20) as usize + offset;
    // Both OpenCC halves are sorted by source, so the search never walks the table.
    let mut low = 0usize;
    let mut high = count;
    while low < high {
        let mid = (low + high) / 2;
        let key = le16(base + mid * 4);
        if key == from {
            return Some(le16(base + mid * 4 + 2));
        }
        if key < from {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    None
}

fn le16(at: usize) -> u16 {
    u16::from_le_bytes([table::BYTES[at], table::BYTES[at + 1]])
}

fn le32(at: usize) -> u32 {
    u32::from_le_bytes([
        table::BYTES[at],
        table::BYTES[at + 1],
        table::BYTES[at + 2],
        table::BYTES[at + 3],
    ])
}

fn key_at(record: usize) -> &'static [u8] {
    let key = &table::BYTES[record + 12..record + 12 + COMPOSE];
    let len = key.iter().position(|&byte| byte == 0).unwrap_or(COMPOSE);
    &key[..len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_carries_its_magic() {
        assert_eq!(&table::BYTES[..4], MAGIC);
    }

    fn first(prefix: &[u8], script: Script) -> char {
        let window = lookup(prefix, script, 0);
        assert!(window.count > 0, "{prefix:?} finds nothing");
        char::from_u32(window.chars[0]).expect("the table holds characters")
    }

    #[test]
    fn a_full_syllable_and_its_prefix_find_the_same_head() {
        for script in [Script::Simplified, Script::Traditional] {
            assert_eq!(first(b"zhong", script), '中');
            assert_eq!(first(b"zho", script), '中');
            assert_eq!(first(b"ni", script), '你');
        }
    }

    #[test]
    fn a_window_holds_eight_and_says_how_many_the_rail_has() {
        let first = lookup(b"yi", Script::Simplified, 0);
        assert!(first.count > WINDOW as u16);
        assert_eq!(first.start, 0);
        let second = lookup(b"yi", Script::Simplified, WINDOW as u16);
        assert_eq!(second.start, WINDOW as u16);
        assert_ne!(first.chars, second.chars);
        assert_eq!(first.count, second.count);
    }

    #[test]
    fn the_two_rails_do_not_offer_each_others_only_forms() {
        let simp = lookup(b"fa", Script::Simplified, 0);
        let trad = lookup(b"fa", Script::Traditional, 0);
        let chars = |window: Candidates| {
            let mut out = alloc::vec::Vec::new();
            for code in &window.chars[..usize::from(window.count.min(WINDOW as u16))] {
                out.push(char::from_u32(*code).unwrap());
            }
            out
        };
        assert!(!chars(simp).contains(&'發'), "the simplified rail hides 發");
        assert!(
            !chars(trad).contains(&'发'),
            "the traditional rail hides 发"
        );
    }

    #[test]
    fn an_unknown_or_empty_prefix_has_no_candidates() {
        assert_eq!(lookup(b"", Script::Simplified, 0), Candidates::default());
        assert_eq!(lookup(b"zzz", Script::Simplified, 0).count, 0);
    }

    #[test]
    fn a_field_converts_one_character_at_a_time_and_keeps_its_length() {
        let mut bytes = "发中".as_bytes().to_vec();
        let len = bytes.len();
        convert(&mut bytes, Script::Traditional);
        assert_eq!(core::str::from_utf8(&bytes).unwrap(), "發中");
        assert_eq!(bytes.len(), len);
        convert(&mut bytes, Script::Simplified);
        assert_eq!(core::str::from_utf8(&bytes).unwrap(), "发中");
        assert_eq!(bytes.len(), len);
    }
}
