//! Segment-aware glob matching and a small recursive walker shared by `replace` and `scan`.

use std::path::{Path, PathBuf};

pub const SKIP_DIRS: &[&str] = &[
    ".git",
    ".devtool",
    ".moon",
    "dist",
    "node_modules",
    "public",
    "target",
];

/// Match a forward-slash relative path against a pattern supporting `*`, `?` and `**`.
pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern
        .trim_start_matches("./")
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let path: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match_segments(&pattern, &path)
}

fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.first() {
        None => path.is_empty(),
        Some(&"**") => {
            match_segments(&pattern[1..], path)
                || (!path.is_empty() && match_segments(pattern, &path[1..]))
        }
        Some(segment) => {
            !path.is_empty()
                && match_segment(segment, path[0])
                && match_segments(&pattern[1..], &path[1..])
        }
    }
}

fn match_segment(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star = None;
    let mut mark = 0;
    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == '?' || pattern[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(at) = star {
            pi = at + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == '*' {
        pi += 1;
    }
    pi == pattern.len()
}

/// Every regular file below `root` in sorted order, skipping named directories.
pub fn walk(root: &Path, skip: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    walk_into(root, skip, &mut found)?;
    found.sort();
    Ok(found)
}

fn walk_into(dir: &Path, skip: &[&str], found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let kind = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", entry.path().display()))?;
        let path = entry.path();
        if kind.is_dir() {
            if skip.contains(&name.as_ref()) {
                continue;
            }
            walk_into(&path, skip, found)?;
        } else if kind.is_file() {
            found.push(path);
        }
    }
    Ok(())
}

/// The path below `root` with forward slashes, or the path itself when outside `root`.
pub fn relative(root: &Path, path: &Path) -> String {
    let trimmed = path.strip_prefix(root).unwrap_or(path);
    trimmed
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_stay_within_a_segment_and_double_stars_cross_segments() {
        assert!(matches("src/*.ts", "src/a.ts"));
        assert!(!matches("src/*.ts", "src/deep/a.ts"));
        assert!(matches("src/**/*.ts", "src/a.ts"));
        assert!(matches("src/**/*.ts", "src/deep/a.ts"));
        assert!(matches("apps/*/src/?.tsx", "apps/ui/src/a.tsx"));
        assert!(!matches("apps/*/src/?.tsx", "apps/ui/src/ab.tsx"));
    }

    #[test]
    fn walk_skips_named_directories() {
        let root = std::env::temp_dir().join(format!("devtool-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("keep")).unwrap();
        std::fs::create_dir_all(root.join("skip")).unwrap();
        std::fs::write(root.join("keep/a.ts"), "a").unwrap();
        std::fs::write(root.join("skip/b.ts"), "b").unwrap();
        let files = walk(&root, &["skip"]).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("keep/a.ts"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
