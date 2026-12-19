//! Map the working tree's changed paths to the checks this repository requires, so a
//! change plan is one command instead of a guessed task list.

use std::path::Path;
use std::process::Command;

use crate::Failure;

#[derive(clap::Args)]
pub struct AffectedArgs {
    /// Execute the planned checks in order and stop at the first failure.
    #[arg(long)]
    pub run: bool,
    /// Per-check deadline used by `--run`.
    #[arg(long, default_value = "600s")]
    pub timeout: String,
    /// Console line cap per check used by `--run` (0 keeps every line).
    #[arg(long, default_value_t = 200)]
    pub max_lines: usize,
    /// Print the changed paths instead of the check plan.
    #[arg(long)]
    pub paths: bool,
}

pub fn run(args: AffectedArgs) -> Result<u8, Failure> {
    let root = crate::docs::repo_root()?;
    let changed = changed_paths(&root)?;
    if args.paths {
        for path in &changed {
            println!("{path}");
        }
        return Ok(0);
    }
    let plan = plan(&changed);
    println!(
        "devtool: {} changed path(s), {} check(s)",
        changed.len(),
        plan.len()
    );
    for (index, command) in plan.iter().enumerate() {
        println!("{}. {}", index + 1, command.join(" "));
    }
    if !args.run {
        return Ok(0);
    }
    let log = root
        .join(".devtool")
        .join(format!("affected-{}.log", std::process::id()));
    for command in plan {
        println!("devtool: running {}", command.join(" "));
        let code = crate::run::run(crate::run::RunArgs {
            timeout: args.timeout.clone(),
            kill_after: "2s".into(),
            idle: "0".into(),
            until: None,
            grep: None,
            context: 0,
            cwd: Some(root.clone()),
            out: Some(log.clone()),
            max_bytes: 65536,
            max_lines: args.max_lines,
            json: false,
            command,
        })?;
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}

pub(crate) fn changed_paths(root: &Path) -> Result<Vec<String>, Failure> {
    let output = Command::new("git")
        .args(["status", "--porcelain=v1", "-z", "--untracked-files=all"])
        .current_dir(root)
        .output()
        .map_err(|error| Failure::missing(format!("git: {error}")))?;
    if !output.status.success() {
        return Err(Failure::missing("git status failed"));
    }
    Ok(parse_status(&output.stdout))
}

fn parse_status(raw: &[u8]) -> Vec<String> {
    let mut paths = Vec::new();
    let mut fields = raw
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    while let Some(field) = fields.next() {
        if field.len() <= 3 {
            continue;
        }
        let status = &field[..2];
        let path = String::from_utf8_lossy(&field[3..]).into_owned();
        if status.contains(&b'R') || status.contains(&b'C') {
            let _ = fields.next();
        }
        paths.push(path);
    }
    paths
}

fn plan(paths: &[String]) -> Vec<Vec<String>> {
    let mut plan: Vec<Vec<String>> = Vec::new();
    let mut push = |parts: &[&str]| {
        let command: Vec<String> = parts.iter().map(|part| part.to_string()).collect();
        if !plan.contains(&command) {
            plan.push(command);
        }
    };
    let touched = |prefix: &str| {
        paths
            .iter()
            .any(|path| path == prefix || path.starts_with(&format!("{prefix}/")))
    };

    if touched("apps/devtool") {
        push(&["moon", "run", "devtool:format"]);
        push(&["moon", "run", "devtool:lint"]);
        push(&["moon", "run", "devtool:test"]);
    }
    if touched("apps/iot-ui") {
        push(&["moon", "run", "iot-ui:typecheck"]);
        push(&["moon", "run", "iot-ui:test"]);
        push(&["moon", "run", "iot-ui:build"]);
    }
    if touched("apps/iot") {
        push(&["moon", "run", "iot:check-s3"]);
        push(&["moon", "run", "iot:check-c6"]);
        push(&["moon", "run", "iot:check-host"]);
        if paths
            .iter()
            .any(|path| path.starts_with("apps/iot") && path.ends_with("Cargo.toml"))
        {
            push(&["moon", "run", "iot:check-features"]);
        }
        if touched("apps/iot/crates/tool") {
            push(&["moon", "run", "iot:test-tool"]);
        }
    }
    if touched("scripts/iot-xtensa.sh") {
        push(&["moon", "run", "iot:check-s3"]);
        push(&["moon", "run", "iot:check-c6"]);
    }
    if touched("apps/server-ui") {
        push(&["moon", "run", "server-ui:typecheck"]);
        push(&["moon", "run", "server-ui:test"]);
    }
    if touched("apps/server") {
        push(&["moon", "run", "server:format"]);
        push(&["moon", "run", "server:lint"]);
        push(&["moon", "run", "server:test"]);
    }
    if touched("libs") {
        push(&["cargo", "check"]);
    }
    if touched("docs") {
        push(&["moon", "run", "docs:check-translation"]);
        push(&["moon", "run", "docs:build"]);
    }
    if touched("Cargo.toml") || touched("Cargo.lock") {
        push(&["cargo", "check"]);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(plan: &[Vec<String>]) -> Vec<String> {
        plan.iter().map(|command| command.join(" ")).collect()
    }

    #[test]
    fn parses_plain_and_rename_status_entries() {
        let raw = b" M apps/iot-ui/src/App.tsx\0?? docs/new.md\0R  new.ts\0old.ts\0";
        assert_eq!(
            parse_status(raw),
            ["apps/iot-ui/src/App.tsx", "docs/new.md", "new.ts"]
        );
    }

    #[test]
    fn maps_changed_projects_to_deduped_checks() {
        let plan = plan(&[
            "apps/iot-ui/src/App.tsx".into(),
            "apps/iot-ui/src/App.tsx".into(),
            "apps/iot/crates/app/src/lib.rs".into(),
            "docs/content/roadmap/cheatsheet.md".into(),
        ]);
        assert_eq!(
            lines(&plan),
            [
                "moon run iot-ui:typecheck",
                "moon run iot-ui:test",
                "moon run iot-ui:build",
                "moon run iot:check-s3",
                "moon run iot:check-c6",
                "moon run iot:check-host",
                "moon run docs:check-translation",
                "moon run docs:build",
            ]
        );
    }

    #[test]
    fn unrelated_paths_produce_no_checks() {
        assert!(plan(&["README.md".into()]).is_empty());
    }
}
