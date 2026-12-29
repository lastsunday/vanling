//! The two directions the API needs: bytes written as JSON without a formatter, and one small
//! object read back from an action body.

use alloc::borrow::Cow;
use alloc::string::String;

use super::wire::{Sink, push_i64, push_u64 as push_wire_u64, push_usize};

pub fn push_string(out: &mut impl Sink, bytes: &[u8]) -> bool {
    out.write(b"\"")
        && match core::str::from_utf8(bytes) {
            Ok(text) => text.chars().all(|character| push_char(out, character)),
            Err(_) => bytes.iter().all(|&byte| push_char(out, char::from(byte))),
        }
        && out.write(b"\"")
}

fn push_char(out: &mut impl Sink, character: char) -> bool {
    match character {
        '"' => out.write(b"\\\""),
        '\\' => out.write(b"\\\\"),
        control if (control as u32) < 0x20 => {
            let code = control as u32;
            let digits = [hex_digit((code >> 4) as u8), hex_digit(code as u8 & 0xf)];
            out.write(b"\\u00") && out.write(&digits)
        }
        printable => {
            let mut buffer = [0u8; 4];
            out.write(printable.encode_utf8(&mut buffer).as_bytes())
        }
    }
}

pub fn push_bssid(out: &mut impl Sink, bssid: [u8; 6]) -> bool {
    for (index, octet) in bssid.iter().enumerate() {
        if index > 0 && !out.write(b":") {
            return false;
        }
        let digits = [hex_digit(octet >> 4), hex_digit(octet & 0xf)];
        if !out.write(&digits) {
            return false;
        }
    }
    true
}

fn hex_digit(value: u8) -> u8 {
    if value < 10 {
        b'0' + value
    } else {
        b'A' + value - 10
    }
}

/// One counter in a JSON object, without the comma's bookkeeping.
pub fn push_field(out: &mut impl Sink, comma: &mut bool, name: &str) -> bool {
    let prefix = *comma;
    *comma = true;
    (!prefix || out.write(b","))
        && out.write(b"\"")
        && out.write(name.as_bytes())
        && out.write(b"\":")
}

pub fn push_number(out: &mut impl Sink, comma: &mut bool, name: &str, value: i64) -> bool {
    push_field(out, comma, name) && push_i64(out, value)
}

pub fn push_count(out: &mut impl Sink, comma: &mut bool, name: &str, value: usize) -> bool {
    push_field(out, comma, name) && push_usize(out, value)
}

pub fn push_u64(out: &mut impl Sink, comma: &mut bool, name: &str, value: u64) -> bool {
    push_field(out, comma, name) && push_wire_u64(out, value)
}

pub fn push_text(out: &mut impl Sink, comma: &mut bool, name: &str, value: &[u8]) -> bool {
    push_field(out, comma, name) && push_string(out, value)
}

pub fn push_bool(out: &mut impl Sink, comma: &mut bool, name: &str, value: bool) -> bool {
    push_field(out, comma, name) && out.write(if value { b"true" } else { b"false" })
}

pub fn push_null(out: &mut impl Sink, comma: &mut bool, name: &str) -> bool {
    push_field(out, comma, name) && out.write(b"null")
}

/// One action body, as the fields this API reads. Plain strings borrow the input bytes so
/// per-message parsing does not fragment the device heap; only escaped text allocates.
pub struct Object<'a> {
    entries: [Option<(Cow<'a, str>, Value<'a>)>; MAX_KEYS],
    len: usize,
}

const MAX_KEYS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value<'a> {
    Str(Cow<'a, str>),
    Int(i64),
    Bool(bool),
    Null,
}

impl<'a> Object<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut parser: Parser<'a> = Parser { bytes, at: 0 };
        parser.space();
        parser.take(b'{')?;
        let mut object = Self {
            entries: core::array::from_fn(|_| None),
            len: 0,
        };
        parser.space();
        if parser.take(b'}').is_some() {
            return parser.end().then_some(object);
        }
        loop {
            parser.space();
            let key = parser.string()?;
            parser.space();
            parser.take(b':')?;
            parser.space();
            let value = parser.value()?;
            let slot = object.entries.get_mut(object.len)?;
            *slot = Some((key, value));
            object.len += 1;
            parser.space();
            if parser.take(b'}').is_some() {
                return parser.end().then_some(object);
            }
            parser.take(b',')?;
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value<'_>> {
        self.entries[..self.len]
            .iter()
            .flatten()
            .find_map(|(name, value)| (name == key).then_some(value))
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Str(text) => Some(text.as_ref()),
            _ => None,
        }
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Value::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn take(&mut self, byte: u8) -> Option<()> {
        (self.peek()? == byte).then(|| self.at += 1)
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn end(&mut self) -> bool {
        self.space();
        self.at == self.bytes.len()
    }

    fn value(&mut self) -> Option<Value<'a>> {
        match self.peek()? {
            b'"' => Some(Value::Str(self.string()?)),
            b't' => self.literal(b"true").map(|()| Value::Bool(true)),
            b'f' => self.literal(b"false").map(|()| Value::Bool(false)),
            b'n' => self.literal(b"null").map(|()| Value::Null),
            b'-' | b'0'..=b'9' => self.number().map(Value::Int),
            _ => None,
        }
    }

    fn literal(&mut self, word: &[u8]) -> Option<()> {
        let end = self.at.checked_add(word.len())?;
        (self.bytes.get(self.at..end)? == word).then(|| self.at = end)
    }

    fn number(&mut self) -> Option<i64> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.at])
            .ok()?
            .parse()
            .ok()
    }

    fn string(&mut self) -> Option<Cow<'a, str>> {
        let bytes = self.bytes;
        self.take(b'"')?;
        let start = self.at;
        let mut out: Option<String> = None;
        loop {
            let segment = self.at;
            while self.at < bytes.len() && bytes[self.at] != b'"' && bytes[self.at] != b'\\' {
                if bytes[self.at] < 0x20 {
                    return None;
                }
                self.at += 1;
            }
            let end = self.at;
            match bytes.get(self.at).copied()? {
                b'"' => {
                    self.at += 1;
                    return Some(match out {
                        Some(mut text) => {
                            if end > segment {
                                text.push_str(core::str::from_utf8(&bytes[segment..end]).ok()?);
                            }
                            Cow::Owned(text)
                        }
                        None => Cow::Borrowed(core::str::from_utf8(&bytes[start..end]).ok()?),
                    });
                }
                b'\\' => {
                    let text = out.get_or_insert_with(String::new);
                    if end > segment {
                        text.push_str(core::str::from_utf8(&bytes[segment..end]).ok()?);
                    }
                    self.at += 1;
                    let escaped = bytes.get(self.at).copied()?;
                    self.at += 1;
                    match escaped {
                        b'"' => text.push('"'),
                        b'\\' => text.push('\\'),
                        b'/' => text.push('/'),
                        b'b' => text.push('\u{8}'),
                        b'f' => text.push('\u{c}'),
                        b'n' => text.push('\n'),
                        b'r' => text.push('\r'),
                        b't' => text.push('\t'),
                        b'u' => {
                            let high = self.hex4()?;
                            let character = if (0xd800..0xdc00).contains(&high) {
                                self.take(b'\\')?;
                                self.take(b'u')?;
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return None;
                                }
                                0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                            } else {
                                high
                            };
                            text.push(char::from_u32(character)?);
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let end = self.at.checked_add(4)?;
        let text = core::str::from_utf8(self.bytes.get(self.at..end)?).ok()?;
        self.at = end;
        u32::from_str_radix(text, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::wire::Bounded;

    #[test]
    fn a_body_reads_back_the_fields_the_page_sent() {
        let object = Object::parse(
            br#"{"op":"network","action":"join","ssid":"caf\u00e9","password":"a\"b","instance":1}"#,
        )
        .expect("a whole object");
        assert_eq!(object.str("op"), Some("network"));
        assert_eq!(object.str("ssid"), Some("café"));
        assert_eq!(object.str("password"), Some("a\"b"));
        assert_eq!(object.int("instance"), Some(1));
        assert_eq!(object.bool("muted"), None);
    }

    #[test]
    fn a_lamp_action_with_its_websocket_envelope_keeps_every_field() {
        let object = Object::parse(
            br#"{"t":"op","id":2,"op":"lamp","instance":0,"mode":"solid","brightness":77,"hue":0,"period":3000,"effect":3}"#,
        )
        .expect("the page's lamp op fits the parser");
        assert_eq!(object.str("t"), Some("op"));
        assert_eq!(object.int("id"), Some(2));
        assert_eq!(object.str("op"), Some("lamp"));
        assert_eq!(object.int("instance"), Some(0));
        assert_eq!(object.str("mode"), Some("solid"));
        assert_eq!(object.int("brightness"), Some(77));
        assert_eq!(object.int("hue"), Some(0));
        assert_eq!(object.int("period"), Some(3_000));
        assert_eq!(object.int("effect"), Some(3));
    }

    #[test]
    fn a_broken_body_is_refused() {
        for body in [
            &b""[..],
            b"{",
            b"{\"a\":}",
            b"{\"a\":1,}",
            b"{\"a\":1} junk",
            b"{\"a\":\"\\uD800\"}",
        ] {
            assert!(Object::parse(body).is_none(), "{body:?} parsed");
        }
    }

    #[test]
    fn a_string_is_written_with_escapes() {
        let mut out = [0u8; 64];
        let mut comma = false;
        let len = {
            let mut sink = Bounded::new(&mut out);
            assert!(push_text(&mut sink, &mut comma, "ssid", b"say \"hi\"\n"));
            sink.written()
        };
        assert_eq!(&out[..len], br#""ssid":"say \"hi\"\u000A""#);
    }
}
