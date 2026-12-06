//! The IME's pinyin table: the font's CJK coverage joined to the readings in
//! `mozillazg/pinyin-data` and the two OpenCC character maps, written as the packed table
//! `iot-app` includes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::font;

const MAGIC: &[u8; 4] = b"VLP3";
const HEADER: usize = 32;
const GROUP: usize = 18;
const KEY: usize = 6;

/// Where the generated table lives: the app includes it, so it ships with the firmware.
pub fn table_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/assets/pinyin.bin")
}

/// Joins `kMandarin.txt` (one reading per character) to the font's coverage, keeping two
/// candidate rails: characters a simplified field can hold, and those a traditional one can.
/// The optional frequency list only puts common characters ahead of rare ones inside a syllable;
/// the OpenCC maps decide which rail a character belongs to and give the character-for-character
/// conversions the script key applies to a whole field.
pub fn write(
    from: &Path,
    freq: Option<&Path>,
    st: Option<&Path>,
    ts: Option<&Path>,
) -> Result<(), String> {
    let covered = coverage()?;
    let common = match freq {
        Some(path) => read_common(path)?,
        None => BTreeSet::new(),
    };
    let mut chars: BTreeMap<u16, (String, u32)> = BTreeMap::new();
    for line in read(from)?.lines() {
        let Some((code, reading)) = split(line) else {
            continue;
        };
        if !covered.contains(&code) {
            continue;
        }
        let Some(syllable) = reading.split(',').next().and_then(strip) else {
            continue;
        };
        let weight = u32::from(common.contains(&code));
        chars.insert(code, (syllable, weight));
    }
    let (mut st_map, mut ts_map) = (BTreeMap::new(), BTreeMap::new());
    let (st_src, st_dst) = match st {
        Some(path) => read_map(path, &covered, &mut st_map)?,
        None => (BTreeSet::new(), BTreeSet::new()),
    };
    let (ts_src, ts_dst) = match ts {
        Some(path) => read_map(path, &covered, &mut ts_map)?,
        None => (BTreeSet::new(), BTreeSet::new()),
    };
    // S = simplified sources plus traditional targets; T is the mirror. A character in both is
    // a shared form and stays on both rails; one only in T is traditional-only.
    let s: BTreeSet<u16> = st_src.union(&ts_dst).copied().collect();
    let t: BTreeSet<u16> = st_dst.union(&ts_src).copied().collect();
    let simp_only: BTreeSet<u16> = s.difference(&t).copied().collect();
    let trad_only: BTreeSet<u16> = t.difference(&s).copied().collect();
    let typed: BTreeSet<u16> = chars.keys().copied().collect();
    let simp: Vec<u16> = typed.difference(&trad_only).copied().collect();
    let trad: Vec<u16> = typed.difference(&simp_only).copied().collect();
    let table = encode(&chars, &simp, &trad, &st_map, &ts_map);
    let path = table_path();
    std::fs::create_dir_all(path.parent().expect("the table has a directory"))
        .map_err(|e| e.to_string())?;
    std::fs::write(&path, &table).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "{} characters, {} syllables, {} sim + {} tra, {} st, {} ts, {} bytes, {}",
        chars.len(),
        syllables(&chars).len(),
        simp.len(),
        trad.len(),
        st_map.len(),
        ts_map.len(),
        table.len(),
        path.display()
    );
    Ok(())
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn split(line: &str) -> Option<(u16, &str)> {
    let rest = line.strip_prefix("U+")?;
    let (code, rest) = rest.split_once(':')?;
    let code = u16::from_str_radix(code, 16).ok()?;
    let reading = rest.split('#').next()?.trim();
    (!reading.is_empty()).then_some((code, reading))
}

fn coverage() -> Result<BTreeSet<u16>, String> {
    let bdf = read(&font::fonts_dir().join("ui12.bdf"))?;
    Ok(font::parse(&bdf)?
        .into_iter()
        .map(|glyph| glyph.code)
        .filter(|code| (0x4E00..=0x9FFF).contains(code))
        .collect())
}

/// The everyday-character list: one reading per line, used only to put the common characters
/// ahead of the rare ones inside a syllable.
fn read_common(path: &Path) -> Result<BTreeSet<u16>, String> {
    Ok(read(path)?
        .lines()
        .filter_map(split)
        .map(|(code, _)| code)
        .collect())
}

/// Tone marks folded to the letters the panel types, `ü` to `v`.
fn strip(reading: &str) -> Option<String> {
    let mut out = String::new();
    for ch in reading.trim().chars() {
        let letter = match ch {
            'a'..='z' => ch,
            'ā' | 'á' | 'ǎ' | 'à' => 'a',
            'ē' | 'é' | 'ě' | 'è' | 'ê' => 'e',
            'ī' | 'í' | 'ǐ' | 'ì' => 'i',
            'ō' | 'ó' | 'ǒ' | 'ò' => 'o',
            'ū' | 'ú' | 'ǔ' | 'ù' => 'u',
            'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' | 'ü' => 'v',
            'ḿ' => 'm',
            'ń' | 'ň' | 'ǹ' => 'n',
            _ => return None,
        };
        out.push(letter);
    }
    (!out.is_empty() && out.len() <= KEY).then_some(out)
}

/// One OpenCC file's first target per source, and the two script sides its lines name. A pair
/// whose target the face cannot draw is still read for membership, but is not written into the
/// conversion table.
fn read_map(
    path: &Path,
    covered: &BTreeSet<u16>,
    map: &mut BTreeMap<u16, u16>,
) -> Result<(BTreeSet<u16>, BTreeSet<u16>), String> {
    let mut keys = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for line in read(path)?.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((from, rest)) = line.split_once('\t') else {
            continue;
        };
        let (Some(from), Some(to)) = (
            single(from),
            rest.split_whitespace().next().and_then(single),
        ) else {
            continue;
        };
        if (0x4E00..=0x9FFF).contains(&from) {
            keys.insert(from);
        }
        if (0x4E00..=0x9FFF).contains(&to) {
            targets.insert(to);
        }
        if covered.contains(&from) && covered.contains(&to) {
            map.insert(from, to);
        }
    }
    Ok((keys, targets))
}

fn single(run: &str) -> Option<u16> {
    let mut chars = run.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let code = ch as u32;
    (code <= 0xFFFF).then_some(code as u16)
}

fn syllables(chars: &BTreeMap<u16, (String, u32)>) -> BTreeMap<&str, Vec<(u16, u32)>> {
    let mut out: BTreeMap<&str, Vec<(u16, u32)>> = BTreeMap::new();
    for (code, (syllable, weight)) in chars {
        out.entry(syllable.as_str())
            .or_default()
            .push((*code, *weight));
    }
    for group in out.values_mut() {
        group.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    }
    out
}

fn encode(
    chars: &BTreeMap<u16, (String, u32)>,
    simp: &[u16],
    trad: &[u16],
    st: &BTreeMap<u16, u16>,
    ts: &BTreeMap<u16, u16>,
) -> Vec<u8> {
    let groups = syllables(chars);
    let simp_set: BTreeSet<u16> = simp.iter().copied().collect();
    let trad_set: BTreeSet<u16> = trad.iter().copied().collect();
    let groups_off = HEADER;
    let simp_off = groups_off + groups.len() * GROUP;
    let trad_off = simp_off + simp.len() * 2;
    let map_off = trad_off + trad.len() * 2;
    let mut out = vec![0u8; map_off + (st.len() + ts.len()) * 4];
    out[..4].copy_from_slice(MAGIC);
    write16(&mut out, 4, groups.len() as u16);
    write16(&mut out, 6, simp.len() as u16);
    write16(&mut out, 8, trad.len() as u16);
    write16(&mut out, 10, groups_off as u16);
    write32(&mut out, 12, simp_off as u32);
    write32(&mut out, 16, trad_off as u32);
    write32(&mut out, 20, map_off as u32);
    write16(&mut out, 24, st.len() as u16);
    write16(&mut out, 26, ts.len() as u16);
    let mut simp_rows: Vec<u16> = Vec::with_capacity(simp.len());
    let mut trad_rows: Vec<u16> = Vec::with_capacity(trad.len());
    for (index, (syllable, group)) in groups.iter().enumerate() {
        let record = groups_off + index * GROUP;
        let simp_start = simp_rows.len() as u32;
        let trad_start = trad_rows.len() as u32;
        for (code, _) in group {
            if simp_set.contains(code) {
                simp_rows.push(*code);
            }
        }
        for (code, _) in group {
            if trad_set.contains(code) {
                trad_rows.push(*code);
            }
        }
        write32(&mut out, record, simp_start);
        write16(
            &mut out,
            record + 4,
            (simp_rows.len() as u32 - simp_start) as u16,
        );
        write32(&mut out, record + 6, trad_start);
        write16(
            &mut out,
            record + 10,
            (trad_rows.len() as u32 - trad_start) as u16,
        );
        out[record + 12..record + 12 + syllable.len()].copy_from_slice(syllable.as_bytes());
    }
    debug_assert_eq!(simp_rows.len(), simp.len());
    debug_assert_eq!(trad_rows.len(), trad.len());
    for (index, &code) in simp_rows.iter().enumerate() {
        out[simp_off + index * 2..simp_off + index * 2 + 2].copy_from_slice(&code.to_le_bytes());
    }
    for (index, &code) in trad_rows.iter().enumerate() {
        out[trad_off + index * 2..trad_off + index * 2 + 2].copy_from_slice(&code.to_le_bytes());
    }
    let mut at = map_off;
    for (&from, &to) in st {
        out[at..at + 2].copy_from_slice(&from.to_le_bytes());
        out[at + 2..at + 4].copy_from_slice(&to.to_le_bytes());
        at += 4;
    }
    for (&from, &to) in ts {
        out[at..at + 2].copy_from_slice(&from.to_le_bytes());
        out[at + 2..at + 4].copy_from_slice(&to.to_le_bytes());
        at += 4;
    }
    out
}

fn write16(out: &mut [u8], at: usize, value: u16) {
    out[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn write32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(entries: &[(u16, &str, u32)]) -> BTreeMap<u16, (String, u32)> {
        entries
            .iter()
            .map(|&(code, syllable, weight)| (code, (syllable.to_owned(), weight)))
            .collect()
    }

    #[test]
    fn a_reading_loses_its_tone_and_keeps_its_letters() {
        assert_eq!(strip("zhōng").as_deref(), Some("zhong"));
        assert_eq!(strip("lǜ").as_deref(), Some("lv"));
        assert_eq!(strip("ér").as_deref(), Some("er"));
        assert_eq!(strip("!"), None);
    }

    #[test]
    fn a_line_splits_into_its_code_and_first_reading() {
        assert_eq!(
            split("U+4E2D: zhōng,zhòng  # 中"),
            Some((0x4E2D, "zhōng,zhòng"))
        );
        assert_eq!(split("not a reading"), None);
    }

    #[test]
    fn encoding_is_the_same_bytes_every_time_and_common_characters_lead() {
        let table = chars(&[
            (0x4E2D, "zhong", 1),
            (0x91CD, "zhong", 1),
            (0x949F, "zhong", 0),
            (0x4E00, "yi", 1),
        ]);
        let simp = [0x4E2D, 0x91CD, 0x949F, 0x4E00];
        let trad = [0x4E2D, 0x91CD, 0x949F, 0x4E00];
        let bytes = encode(&table, &simp, &trad, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(
            bytes,
            encode(&table, &simp, &trad, &BTreeMap::new(), &BTreeMap::new())
        );
        assert_eq!(&bytes[..4], MAGIC);
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 2, "two syllables");
        assert_eq!(
            u16::from_le_bytes([bytes[6], bytes[7]]),
            4,
            "four simplified chars"
        );
        assert_eq!(
            u16::from_le_bytes([bytes[8], bytes[9]]),
            4,
            "four traditional chars"
        );
        assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), HEADER as u16);
        let zhong = HEADER + GROUP;
        assert_eq!(
            u32::from_le_bytes([
                bytes[zhong],
                bytes[zhong + 1],
                bytes[zhong + 2],
                bytes[zhong + 3]
            ]),
            1,
            "yi comes first, so zhong starts after it"
        );
        assert_eq!(
            u16::from_le_bytes([bytes[zhong + 4], bytes[zhong + 5]]),
            3,
            "three of them"
        );
        assert_eq!(
            &bytes[zhong + 12..zhong + 17],
            b"zhong",
            "the group keeps its whole syllable"
        );
    }

    #[test]
    fn a_character_map_marks_its_two_sides() {
        let table = "發\t发\n发\t發\n".to_string();
        let path = std::env::temp_dir().join("iot-tool-st-test.txt");
        std::fs::write(&path, table).expect("a fixture");
        let covered: BTreeSet<u16> = [0x53D1, 0x767C].into_iter().collect();
        let mut map = BTreeMap::new();
        let (keys, targets) = read_map(&path, &covered, &mut map).expect("a map");
        assert!(
            keys.contains(&0x53D1) && keys.contains(&0x767C),
            "both are sources"
        );
        assert!(targets.contains(&0x53D1) && targets.contains(&0x767C));
        assert_eq!(map.get(&0x53D1), Some(&0x767C));
        let _ = std::fs::remove_file(path);
    }
}
