//! Asserted text replacement: a bulk edit that hits nothing, or several places without
//! `--all`, fails instead of half-applying — so a stale pattern is never reported as done.

use std::path::PathBuf;

/// One replacement, as the command line spells it out.
#[derive(Debug)]
pub struct Replace {
    pub file: PathBuf,
    pub old: String,
    pub new: String,
    pub all: bool,
    pub dry_run: bool,
    pub backup: bool,
}

pub fn replace(edit: &Replace) -> Result<(), String> {
    let file = &edit.file;
    if edit.old.is_empty() {
        return Err("--old is empty".into());
    }
    if edit.old == edit.new {
        return Err("--old and --new are identical".into());
    }
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let hits = text.matches(edit.old.as_str()).count();
    if hits == 0 {
        return Err(format!(
            "{} does not contain {:?}",
            file.display(),
            preview(&edit.old)
        ));
    }
    if hits > 1 && !edit.all {
        return Err(format!(
            "{} occurs {hits} times in {}; pass --all to replace every one",
            preview(&edit.old),
            file.display()
        ));
    }
    if edit.dry_run {
        println!("{}: would replace {hits} occurrence(s)", file.display());
        return Ok(());
    }
    if edit.backup {
        let backup = PathBuf::from(format!("{}.bak", file.display()));
        std::fs::copy(file, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    }
    let updated = text.replacen(
        edit.old.as_str(),
        &edit.new,
        if edit.all { usize::MAX } else { 1 },
    );
    std::fs::write(file, updated).map_err(|e| format!("{}: {e}", file.display()))?;
    println!("{}: replaced {hits} occurrence(s)", file.display());
    Ok(())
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
            "iot-tool-text-{}-{}-{name}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, text).unwrap();
        path
    }

    fn edit(file: &Path, old: &str, new: &str) -> Replace {
        Replace {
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
        replace(&edit(&file, "keep", "kept")).unwrap();
        assert_eq!(read(&file), "a\nkept\nb\n");
    }

    #[test]
    fn a_pattern_that_is_gone_is_an_error_naming_the_file() {
        let file = scratch("absent", "a\n");
        let error = replace(&edit(&file, "nowhere", "x")).unwrap_err();
        assert!(error.contains("does not contain"), "{error}");
        assert!(error.contains("absent"), "{error}");
        assert_eq!(read(&file), "a\n");
    }

    #[test]
    fn several_hits_need_all_and_then_all_go() {
        let file = scratch("twice", "x y x\n");
        let error = replace(&edit(&file, "x", "z")).unwrap_err();
        assert!(error.contains("--all"), "{error}");
        let mut every = edit(&file, "x", "z");
        every.all = true;
        replace(&every).unwrap();
        assert_eq!(read(&file), "z y z\n");
    }

    #[test]
    fn a_dry_run_leaves_the_file_alone() {
        let file = scratch("dry", "a\n");
        let mut dry = edit(&file, "a", "b");
        dry.dry_run = true;
        replace(&dry).unwrap();
        assert_eq!(read(&file), "a\n");
    }

    #[test]
    fn a_backup_keeps_the_bytes_that_were_there() {
        let file = scratch("backup", "a\n");
        let mut kept = edit(&file, "a", "b");
        kept.backup = true;
        replace(&kept).unwrap();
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
