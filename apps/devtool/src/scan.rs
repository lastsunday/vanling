//! Scan source files against regex rules kept in the repository; hits exit 1 so the
//! same command works as a pre-commit/CI guard.

use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value;

use crate::Failure;
use crate::glob;

#[derive(clap::Args)]
pub struct ScanArgs {
    /// Rule file; defaults to `apps/devtool/rules.json` (resolved from the repo root).
    #[arg(long, default_value = "apps/devtool/rules.json")]
    pub rules: PathBuf,
    /// Scan only paths in the current git change set.
    #[arg(long)]
    pub changed: bool,
    /// Root directory for file discovery.
    #[arg(long)]
    pub root: Option<PathBuf>,
}

#[derive(Debug)]
struct Rule {
    name: String,
    globs: Vec<String>,
    pattern: Regex,
    message: String,
}

#[derive(Debug)]
struct Rules {
    exclude: Vec<String>,
    rules: Vec<Rule>,
}

pub fn run(args: ScanArgs) -> Result<u8, Failure> {
    let root = match args.root {
        Some(root) => root,
        None => crate::docs::repo_root()?,
    };
    let rules_path = resolve_rules(&root, &args.rules)?;
    let text = std::fs::read_to_string(&rules_path)
        .map_err(|error| Failure::missing(format!("{}: {error}", rules_path.display())))?;
    let rules = parse_rules(&text)?;
    let skip = glob::SKIP_DIRS;
    let files: Vec<(PathBuf, String)> = if args.changed {
        let changed = crate::affected::changed_paths(&root)?;
        changed
            .into_iter()
            .map(|path| (root.join(&path), path))
            .filter(|(path, _)| path.is_file())
            .collect()
    } else {
        let files = glob::walk(&root, skip).map_err(Failure::missing)?;
        files
            .into_iter()
            .map(|path| {
                let relative = glob::relative(&root, &path);
                (path, relative)
            })
            .collect()
    };

    let mut hits = 0usize;
    let mut hit_files = 0usize;
    let mut scanned = 0usize;
    for (path, relative) in files {
        if rules
            .exclude
            .iter()
            .any(|pattern| glob::matches(pattern, &relative))
        {
            continue;
        }
        let applicable: Vec<&Rule> = rules
            .rules
            .iter()
            .filter(|rule| {
                rule.globs
                    .iter()
                    .any(|pattern| glob::matches(pattern, &relative))
            })
            .collect();
        if applicable.is_empty() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() > 4 * 1024 * 1024 || bytes[..bytes.len().min(8192)].contains(&0) {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        scanned += 1;
        let mut file_hits = 0usize;
        for (index, line) in content.lines().enumerate() {
            for rule in &applicable {
                if rule.pattern.is_match(line) {
                    println!(
                        "{relative}:{}: [{}] {}: {}",
                        index + 1,
                        rule.name,
                        rule.message,
                        preview(line)
                    );
                    hits += 1;
                    file_hits += 1;
                }
            }
        }
        if file_hits > 0 {
            hit_files += 1;
        }
    }
    if hits == 0 {
        println!("devtool scan: clean ({scanned} file(s))");
        Ok(0)
    } else {
        println!("devtool scan: {hits} hit(s) in {hit_files} file(s)");
        Ok(1)
    }
}

fn resolve_rules(root: &Path, given: &Path) -> Result<PathBuf, Failure> {
    if given.exists() {
        return Ok(given.to_path_buf());
    }
    let from_root = root.join(given);
    if given.is_relative() && from_root.exists() {
        return Ok(from_root);
    }
    Err(Failure::missing(format!(
        "{}: rule file not found",
        given.display()
    )))
}

fn parse_rules(text: &str) -> Result<Rules, Failure> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| Failure::usage(format!("rules: {error}")))?;
    let rules = value
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| Failure::usage("rules: missing \"rules\" array"))?;
    let exclude = string_list(value.get("exclude"), "exclude")?;
    let mut parsed = Vec::new();
    for (index, entry) in rules.iter().enumerate() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::usage(format!("rules[{index}]: missing \"name\"")))?
            .to_string();
        let globs = string_list(entry.get("globs"), &format!("rules[{index}].globs"))?;
        if globs.is_empty() {
            return Err(Failure::usage(format!(
                "rules[{index}] ({name}): \"globs\" is empty"
            )));
        }
        let source = entry
            .get("pattern")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Failure::usage(format!("rules[{index}] ({name}): missing \"pattern\""))
            })?;
        let pattern = Regex::new(source)
            .map_err(|error| Failure::usage(format!("rules[{index}] ({name}): {error}")))?;
        let message = entry
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("forbidden pattern")
            .to_string();
        parsed.push(Rule {
            name,
            globs,
            pattern,
            message,
        });
    }
    Ok(Rules {
        exclude,
        rules: parsed,
    })
}

fn string_list(value: Option<&Value>, label: &str) -> Result<Vec<String>, Failure> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Failure::usage(format!("rules: {label} must contain strings")))
            })
            .collect(),
        Some(_) => Err(Failure::usage(format!(
            "rules: {label} must be an array of strings"
        ))),
    }
}

fn preview(line: &str) -> String {
    let trimmed = line.trim();
    let mut shown: String = trimmed.chars().take(120).collect();
    if trimmed.chars().count() > 120 {
        shown.push('…');
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_rule_and_rejects_a_bad_regex() {
        let rules = parse_rules(
            r#"{"exclude":["dist/**"],"rules":[{"name":"n","globs":["src/**/*.ts"],"pattern":"bad","message":"m"}]}"#,
        )
        .unwrap();
        assert_eq!(rules.exclude, ["dist/**"]);
        assert_eq!(rules.rules.len(), 1);
        assert!(rules.rules[0].pattern.is_match("a bad line"));
        let error =
            parse_rules(r#"{"rules":[{"name":"n","globs":["*.ts"],"pattern":"("}]}"#).unwrap_err();
        assert_eq!(error.code(), 2);
    }
}
