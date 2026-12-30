//! The `source_file_hash` in every `.en.md` frontmatter: the check that a translation is
//! not silently behind its Chinese page.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Failure;

#[derive(clap::Subcommand)]
pub enum What {
    /// Verify every translated page; --write recomputes the ones whose source moved on.
    #[command(after_help = "Examples:\n  \
            devtool docs translation\n  \
            devtool docs translation --write")]
    Translation {
        #[arg(long)]
        write: bool,
    },
}

pub fn run(what: What) -> Result<u8, Failure> {
    match what {
        What::Translation { write } => translation(write),
    }
}

fn translation(write: bool) -> Result<u8, Failure> {
    let root = repo_root()?;
    let pages = english_pages(&root.join("docs/content"))?;
    if pages.is_empty() {
        return Err(Failure::missing("no .en.md pages under docs/content"));
    }
    let mut pending = 0;
    let mut blocked = 0;
    for page in &pages {
        let name = page
            .strip_prefix(&root)
            .unwrap_or(page)
            .display()
            .to_string();
        let source = source_page(page);
        if !source.is_file() {
            println!("missing source: {name}");
            blocked += 1;
            continue;
        }
        let hash = hash_object(&source)?;
        let text = std::fs::read_to_string(page)
            .map_err(|error| Failure::missing(format!("{}: {error}", page.display())))?;
        match stored_hash(&text) {
            None => {
                println!("untranslated: {name}");
                blocked += 1;
            }
            Some(stored) if stored == hash => {}
            Some(stored) => {
                if write {
                    let updated = rewrite(&text, &hash, &utc_now()).ok_or_else(|| {
                        Failure::missing(format!("{name}: no source_file_hash line to rewrite"))
                    })?;
                    std::fs::write(page, updated).map_err(|error| {
                        Failure::missing(format!("{}: {error}", page.display()))
                    })?;
                    println!(
                        "rewrote: {name} {} -> {hash}",
                        &stored[..8.min(stored.len())]
                    );
                } else {
                    println!("stale: {name} ({stored} -> {hash})");
                }
                pending += 1;
            }
        }
    }
    if blocked > 0 {
        return Err(Failure::missing(format!(
            "{blocked} page(s) the writer cannot fix"
        )));
    }
    match (pending, write) {
        (0, _) => {
            println!("{} translated pages up to date", pages.len());
            Ok(0)
        }
        (count, true) => {
            println!("{count} of {} rewritten", pages.len());
            Ok(0)
        }
        (count, false) => Err(Failure::missing(format!(
            "{count} of {} pages stale; run `devtool docs translation --write`",
            pages.len()
        ))),
    }
}

pub(crate) fn repo_root() -> Result<PathBuf, Failure> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| Failure::missing(format!("git: {error}")))?;
    if !output.status.success() {
        return Err(Failure::missing("not inside a git checkout"));
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(PathBuf::from(root))
}

fn hash_object(path: &Path) -> Result<String, Failure> {
    let output = Command::new("git")
        .arg("hash-object")
        .arg(path)
        .output()
        .map_err(|error| Failure::missing(format!("git: {error}")))?;
    if !output.status.success() {
        return Err(Failure::missing(format!(
            "git hash-object {}",
            path.display()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn english_pages(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let entries = std::fs::read_dir(&path)
            .map_err(|error| Failure::missing(format!("{}: {error}", path.display())))?;
        for entry in entries {
            let entry =
                entry.map_err(|error| Failure::missing(format!("{}: {error}", path.display())))?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.to_string_lossy().ends_with(".en.md") {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn source_page(page: &Path) -> PathBuf {
    let text = page.to_string_lossy();
    let stem = text.strip_suffix(".en.md").unwrap_or(&text);
    PathBuf::from(format!("{stem}.md"))
}

/// The hash the frontmatter claims, if it claims one.
fn stored_hash(text: &str) -> Option<String> {
    let line = text
        .lines()
        .find(|line| line.starts_with("source_file_hash"))?;
    let value = line.split('"').nth(1)?;
    Some(value.to_string())
}

/// The same page with a fresh hash and stamp, keeping every other line and ending as it was.
fn rewrite(text: &str, hash: &str, stamp: &str) -> Option<String> {
    let stamped = text.lines().any(|line| line.starts_with("translated_at"));
    let mut out = String::with_capacity(text.len() + 64);
    let mut wrote_hash = false;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        if body.starts_with("source_file_hash") {
            out.push_str(&format!("source_file_hash = \"{hash}\"{ending}"));
            if !stamped {
                out.push_str(&format!("translated_at = \"{stamp}\"\n"));
            }
            wrote_hash = true;
        } else if body.starts_with("translated_at") {
            out.push_str(&format!("translated_at = \"{stamp}\"{ending}"));
            wrote_hash = true;
        } else {
            out.push_str(line);
        }
    }
    wrote_hash.then_some(out)
}

/// UTC in the frontmatter's own format, from the civil-from-days algorithm.
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0);
    stamp(secs)
}

fn stamp(secs: u64) -> String {
    let (year, month, day) = civil(secs / 60 / 60 / 24);
    let rest = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn civil(days: u64) -> (i64, u32, u32) {
    let shifted = days as i64 + 719_468;
    let era = shifted.div_euclid(146_097);
    let year_of_era = shifted.rem_euclid(146_097);
    let yoe =
        (year_of_era - year_of_era / 1460 + year_of_era / 36_524 - year_of_era / 146_096) / 365;
    let doy = year_of_era - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "+++\ntitle = \"x\"\n[extra]\nsource_file_hash = \"old\"\ntranslated_at = \"2026-01-01T00:00:00Z\"\n+++\n\n# Body\n";

    #[test]
    fn the_hash_is_read_back_out_of_the_frontmatter() {
        assert_eq!(stored_hash(PAGE).as_deref(), Some("old"));
        assert_eq!(stored_hash("+++\ntitle = \"x\"\n+++\n"), None);
    }

    #[test]
    fn a_rewrite_touches_only_the_two_stamp_lines() {
        let out = rewrite(PAGE, "new", "2026-12-14T04:00:00Z").unwrap();
        assert_eq!(
            out,
            "+++\ntitle = \"x\"\n[extra]\nsource_file_hash = \"new\"\ntranslated_at = \"2026-12-14T04:00:00Z\"\n+++\n\n# Body\n"
        );
        assert_eq!(stored_hash(&out).as_deref(), Some("new"));
    }

    #[test]
    fn a_page_without_a_stamp_gets_one_after_the_hash() {
        let bare = "+++\n[extra]\nsource_file_hash = \"old\"\n+++\n";
        let out = rewrite(bare, "new", "stamp").unwrap();
        assert!(
            out.contains("source_file_hash = \"new\"\ntranslated_at = \"stamp\"\n"),
            "{out}"
        );
    }

    #[test]
    fn a_page_without_a_hash_line_is_not_rewritten() {
        assert_eq!(rewrite("+++\ntitle = \"x\"\n+++\n", "new", "stamp"), None);
    }

    #[test]
    fn the_stamp_names_the_day_the_run_happened() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(stamp(20_801 * 86_400 + 3600), "2026-12-14T01:00:00Z");
        assert_eq!(stamp(19_782 * 86_400), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn an_english_page_maps_back_to_its_chinese_source() {
        assert_eq!(
            source_page(Path::new("/r/docs/content/a/b.en.md")),
            PathBuf::from("/r/docs/content/a/b.md")
        );
    }
}
