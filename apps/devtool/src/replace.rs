//! Asserted text replacement: a pattern that is gone, or several hits without `--all`,
//! fails instead of half-applying — so a stale pattern is never reported as done.

use std::path::PathBuf;

use crate::Failure;

#[derive(clap::Args)]
pub struct ReplaceArgs {
    #[arg(long)]
    pub file: PathBuf,
    /// Text to find; `@path` reads it from a file.
    #[arg(long)]
    pub old: String,
    /// Replacement; `@path` reads it from a file.
    #[arg(long)]
    pub new: String,
    /// Replace every occurrence instead of refusing an ambiguous one.
    #[arg(long)]
    pub all: bool,
    /// Show what would change and leave the file alone.
    #[arg(long)]
    pub dry_run: bool,
    /// Keep a `.bak` copy of the original bytes.
    #[arg(long)]
    pub backup: bool,
}

pub fn replace(args: ReplaceArgs) -> Result<u8, Failure> {
    let old = value(&args.old)?;
    let new = value(&args.new)?;
    if old.is_empty() {
        return Err(Failure::usage("--old is empty"));
    }
    if old == new {
        return Err(Failure::usage("--old and --new are identical"));
    }
    let file = &args.file;
    let text = std::fs::read_to_string(file)
        .map_err(|error| Failure::missing(format!("{}: {error}", file.display())))?;
    let hits = text.matches(old.as_str()).count();
    if hits == 0 {
        return Err(Failure::missing(format!(
            "{} does not contain {:?}",
            file.display(),
            preview(&old)
        )));
    }
    if hits > 1 && !args.all {
        return Err(Failure::missing(format!(
            "{:?} occurs {hits} times in {}; pass --all to replace every one",
            preview(&old),
            file.display()
        )));
    }
    if args.dry_run {
        println!("{}: would replace {hits} occurrence(s)", file.display());
        return Ok(0);
    }
    if args.backup {
        let backup = PathBuf::from(format!("{}.bak", file.display()));
        std::fs::copy(file, &backup)
            .map_err(|error| Failure::missing(format!("{}: {error}", backup.display())))?;
    }
    let updated = text.replacen(old.as_str(), &new, if args.all { usize::MAX } else { 1 });
    std::fs::write(file, updated)
        .map_err(|error| Failure::missing(format!("{}: {error}", file.display())))?;
    println!("{}: replaced {hits} occurrence(s)", file.display());
    Ok(0)
}

/// `@path` reads the text from a file, so a block edit needs no shell quoting.
fn value(raw: &str) -> Result<String, Failure> {
    match raw.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|error| Failure::missing(format!("{path}: {error}"))),
        None => Ok(raw.to_string()),
    }
}

/// The first line only: a multi-line pattern still prints as one readable line.
fn preview(text: &str) -> String {
    let line = text.lines().next().unwrap_or("");
    let mut shown: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        shown.push('…');
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn scratch(name: &str, text: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "devtool-replace-{}-{}-{name}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, text).unwrap();
        path
    }

    fn edit(file: &Path, old: &str, new: &str) -> ReplaceArgs {
        ReplaceArgs {
            file: file.to_path_buf(),
            old: old.into(),
            new: new.into(),
            all: false,
            dry_run: false,
            backup: false,
        }
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn one_hit_is_replaced_and_the_rest_is_untouched() {
        let file = scratch("once", "a\nkeep\nb\n");
        replace(edit(&file, "keep", "kept")).unwrap();
        assert_eq!(read(&file), "a\nkept\nb\n");
    }

    #[test]
    fn a_pattern_that_is_gone_names_the_file() {
        let file = scratch("absent", "a\n");
        let error = replace(edit(&file, "nowhere", "x")).unwrap_err();
        assert!(error.to_string().contains("does not contain"), "{error}");
        assert!(error.to_string().contains("absent"), "{error}");
        assert_eq!(read(&file), "a\n");
    }

    #[test]
    fn several_hits_need_all_and_then_all_go() {
        let file = scratch("twice", "x y x\n");
        let error = replace(edit(&file, "x", "z")).unwrap_err();
        assert!(error.to_string().contains("--all"), "{error}");
        let mut every = edit(&file, "x", "z");
        every.all = true;
        replace(every).unwrap();
        assert_eq!(read(&file), "z y z\n");
    }

    #[test]
    fn a_dry_run_leaves_the_file_alone() {
        let file = scratch("dry", "a\n");
        let mut dry = edit(&file, "a", "b");
        dry.dry_run = true;
        replace(dry).unwrap();
        assert_eq!(read(&file), "a\n");
    }

    #[test]
    fn a_backup_keeps_the_bytes_that_were_there() {
        let file = scratch("backup", "a\n");
        let mut kept = edit(&file, "a", "b");
        kept.backup = true;
        replace(kept).unwrap();
        assert_eq!(read(&file), "b\n");
        let backup = PathBuf::from(format!("{}.bak", file.display()));
        assert_eq!(read(&backup), "a\n");
        let _ = std::fs::remove_file(backup);
    }

    #[test]
    fn a_multi_line_pattern_still_previews_as_one_line() {
        assert_eq!(preview("first\nsecond"), "first");
    }
}
