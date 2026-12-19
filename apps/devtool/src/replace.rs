//! Asserted text replacement: a pattern that is gone, or several hits without `--all`,
//! fails instead of half-applying — so a stale pattern is never reported as done. A glob
//! applies the same assertion across a set of files and checks the total with `--expect`.

use std::path::PathBuf;

use crate::Failure;
use crate::glob;

#[derive(clap::Args)]
pub struct ReplaceArgs {
    /// One file to edit.
    #[arg(long, conflicts_with = "glob")]
    pub file: Option<PathBuf>,
    /// Files to edit, matched by a glob under `--root` (supports `*`, `?`, `**`).
    #[arg(long, value_name = "GLOB")]
    pub glob: Option<String>,
    /// Directory `--glob` walks.
    #[arg(long, default_value = ".")]
    pub root: PathBuf,
    /// Text to find; `@path` reads it from a file.
    #[arg(long)]
    pub old: String,
    /// Replacement; `@path` reads it from a file.
    #[arg(long)]
    pub new: String,
    /// Replace every occurrence in a file instead of refusing an ambiguous one.
    #[arg(long)]
    pub all: bool,
    /// Require this many hits in total before writing anything.
    #[arg(long)]
    pub expect: Option<usize>,
    /// Show what would change and leave the files alone.
    #[arg(long)]
    pub dry_run: bool,
    /// Keep a `.bak` copy of each original.
    #[arg(long)]
    pub backup: bool,
}

struct Hit {
    file: PathBuf,
    text: String,
    hits: usize,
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
    let single = match (&args.file, &args.glob) {
        (Some(_), Some(_)) => return Err(Failure::usage("pass either --file or --glob, not both")),
        (None, None) => return Err(Failure::usage("one of --file or --glob is required")),
        (Some(file), None) => Some(file.clone()),
        (None, Some(pattern)) => {
            let files = glob::walk(&args.root, glob::SKIP_DIRS).map_err(Failure::missing)?;
            let matched: Vec<PathBuf> = files
                .into_iter()
                .filter(|path| glob::matches(pattern, &glob::relative(&args.root, path)))
                .collect();
            if matched.is_empty() {
                return Err(Failure::missing(format!(
                    "no files match {pattern:?} under {}",
                    args.root.display()
                )));
            }
            let mut pending = scan(&matched, &old, args.all, false)?;
            let total: usize = pending.iter().map(|hit| hit.hits).sum();
            if let Some(expect) = args.expect
                && expect != total
            {
                return Err(Failure::missing(format!(
                    "expected {expect} hit(s), found {total} in {} matched file(s)",
                    matched.len()
                )));
            }
            if total == 0 {
                return Err(Failure::missing(format!(
                    "{:?} occurs in none of the {} matched file(s)",
                    preview(&old),
                    matched.len()
                )));
            }
            return write_hits(&mut pending, total, &old, &new, &args);
        }
    };
    let file = single.expect("single file branch");
    let mut pending = scan(&[file], &old, args.all, true)?;
    let total: usize = pending.iter().map(|hit| hit.hits).sum();
    if let Some(expect) = args.expect
        && expect != total
    {
        return Err(Failure::missing(format!(
            "expected {expect} hit(s), found {total}"
        )));
    }
    write_hits(&mut pending, total, &old, &new, &args)
}

fn scan(
    files: &[PathBuf],
    old: &str,
    all: bool,
    absent_is_error: bool,
) -> Result<Vec<Hit>, Failure> {
    let mut pending = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(file)
            .map_err(|error| Failure::missing(format!("{}: {error}", file.display())))?;
        let hits = text.matches(old).count();
        if hits == 0 {
            if absent_is_error {
                return Err(Failure::missing(format!(
                    "{} does not contain {:?}",
                    file.display(),
                    preview(old)
                )));
            }
            continue;
        }
        if hits > 1 && !all {
            return Err(Failure::missing(format!(
                "{:?} occurs {hits} times in {}; pass --all to replace every one",
                preview(old),
                file.display()
            )));
        }
        pending.push(Hit {
            file: file.clone(),
            text,
            hits,
        });
    }
    Ok(pending)
}

fn write_hits(
    pending: &mut [Hit],
    total: usize,
    old: &str,
    new: &str,
    args: &ReplaceArgs,
) -> Result<u8, Failure> {
    if args.dry_run {
        for hit in pending.iter() {
            println!(
                "{}: would replace {} occurrence(s)",
                hit.file.display(),
                hit.hits
            );
        }
        println!(
            "total: would replace {total} occurrence(s) in {} file(s)",
            pending.len()
        );
        return Ok(0);
    }
    for hit in pending.iter() {
        if args.backup {
            let backup = PathBuf::from(format!("{}.bak", hit.file.display()));
            std::fs::copy(&hit.file, &backup)
                .map_err(|error| Failure::missing(format!("{}: {error}", backup.display())))?;
        }
        let updated = hit.text.replace(old, new);
        std::fs::write(&hit.file, updated)
            .map_err(|error| Failure::missing(format!("{}: {error}", hit.file.display())))?;
        println!(
            "{}: replaced {} occurrence(s)",
            hit.file.display(),
            hit.hits
        );
    }
    println!(
        "total: replaced {total} occurrence(s) in {} file(s)",
        pending.len()
    );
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
            file: Some(file.to_path_buf()),
            glob: None,
            root: PathBuf::from("."),
            old: old.into(),
            new: new.into(),
            all: false,
            expect: None,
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

    #[test]
    fn a_glob_replaces_only_matching_files_and_expect_checks_the_total() {
        let root = std::env::temp_dir().join(format!(
            "devtool-replace-glob-{}-{}",
            std::process::id(),
            AtomicUsize::new(0).fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("other")).unwrap();
        std::fs::write(root.join("src/a.ts"), "old\n").unwrap();
        std::fs::write(root.join("src/b.ts"), "old old\n").unwrap();
        std::fs::write(root.join("other/c.ts"), "old\n").unwrap();

        let mut args = edit(&root.join("src/a.ts"), "old", "new");
        args.file = None;
        args.glob = Some("src/**/*.ts".into());
        args.root = root.clone();
        args.all = true;
        args.expect = Some(3);
        replace(args).unwrap();

        assert_eq!(read(&root.join("src/a.ts")), "new\n");
        assert_eq!(read(&root.join("src/b.ts")), "new new\n");
        assert_eq!(read(&root.join("other/c.ts")), "old\n");

        let mut mismatch = edit(&root.join("src/a.ts"), "new", "x");
        mismatch.file = None;
        mismatch.glob = Some("src/**/*.ts".into());
        mismatch.root = root.clone();
        mismatch.all = true;
        mismatch.expect = Some(9);
        let error = replace(mismatch).unwrap_err();
        assert!(error.to_string().contains("expected 9"), "{error}");
        assert_eq!(read(&root.join("src/a.ts")), "new\n");
        let _ = std::fs::remove_dir_all(&root);
    }
}
