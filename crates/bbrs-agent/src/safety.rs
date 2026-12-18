use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SafetyViolation {
    DestructiveGit,
    DestructiveFilesystem,
    ShellFileRewrite,
    RepositoryWideFormatter,
}

impl SafetyViolation {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::DestructiveGit => {
                "destructive Git commands that can discard uncommitted work are disabled \
                 (including git checkout, restore, reset, clean, stash, switch, and force operations)"
            }
            Self::DestructiveFilesystem => {
                "recursive deletion or overwrite commands are disabled; remove only explicitly \
                 verified paths with a narrower operation"
            }
            Self::ShellFileRewrite => {
                "direct shell file rewrites are disabled because they bypass encoding checks and \
                 transactional rollback; use Edit or Write for workspace files"
            }
            Self::RepositoryWideFormatter => {
                "repository-wide formatters are disabled because they can rewrite unrelated user \
                 changes; run a read-only format check or format explicitly selected files"
            }
        }
    }
}

pub(crate) fn assess_tool_call(tool_name: &str, input: &Value) -> Option<SafetyViolation> {
    if tool_name != "ExecCommand" {
        return None;
    }
    let command = input.get("cmd").and_then(Value::as_str)?;
    assess_command(command)
}

pub(crate) fn assess_command(command: &str) -> Option<SafetyViolation> {
    for segment in command_segments(command) {
        let lower = segment.to_ascii_lowercase();
        let tokens: Vec<&str> = lower.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }

        if is_destructive_git(&tokens) {
            return Some(SafetyViolation::DestructiveGit);
        }
        if is_destructive_filesystem(&tokens) {
            return Some(SafetyViolation::DestructiveFilesystem);
        }
        if is_shell_file_rewrite(&lower, &tokens) {
            return Some(SafetyViolation::ShellFileRewrite);
        }
        if is_repository_wide_formatter(&tokens) {
            return Some(SafetyViolation::RepositoryWideFormatter);
        }
    }
    None
}

fn is_shell_file_rewrite(command: &str, tokens: &[&str]) -> bool {
    const WRITERS: &[&str] = &[
        "set-content",
        "add-content",
        "out-file",
        "clear-content",
        "writealltext",
        "writeallbytes",
        "writealllines",
        "writefilesync",
        "writefile",
        "write_text",
        "write_bytes",
        "tee",
    ];
    if tokens
        .iter()
        .any(|token| WRITERS.iter().any(|writer| token.contains(writer)))
    {
        return true;
    }
    if has_token_sequence(tokens, &["sed", "-i"])
        || has_token_sequence(tokens, &["sed", "--in-place"])
        || has_token_sequence(tokens, &["perl", "-i"])
        || has_token_sequence(tokens, &["perl", "-pi"])
    {
        return true;
    }
    if command.contains("open(")
        && (command.contains("'w'")
            || command.contains("\"w\"")
            || command.contains("'a'")
            || command.contains("\"a\""))
    {
        return true;
    }
    let without_safe_redirects = command
        .replace("2>&1", "")
        .replace(">&2", "")
        .replace("2>$null", "")
        .replace(">$null", "")
        .replace("> /dev/null", "")
        .replace(">/dev/null", "");
    without_safe_redirects.contains('>')
}

fn command_segments(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(['\n', '\r', ';'])
        .flat_map(|part| part.split("&&"))
        .flat_map(|part| part.split("||"))
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

fn is_destructive_git(tokens: &[&str]) -> bool {
    let Some(git_index) = tokens.iter().position(|token| *token == "git") else {
        return false;
    };
    let args = &tokens[git_index + 1..];
    let Some(command) = args.first().copied() else {
        return false;
    };

    match command {
        "checkout" | "restore" | "reset" | "clean" | "stash" | "switch" => true,
        "rebase" | "merge" => true,
        "branch" => args
            .iter()
            .any(|arg| *arg == "-d" || *arg == "-D" || *arg == "--delete"),
        "push" => args
            .iter()
            .any(|arg| *arg == "--force" || *arg == "-f" || arg.starts_with("--force-with-lease")),
        _ => false,
    }
}

fn is_destructive_filesystem(tokens: &[&str]) -> bool {
    let Some(command_index) = tokens
        .iter()
        .position(|token| matches!(*token, "rm" | "remove-item" | "ri" | "del" | "erase" | "rmdir" | "rd"))
    else {
        return false;
    };
    let command = tokens[command_index];
    let args = &tokens[command_index + 1..];

    match command {
        "rm" => args.iter().any(|arg| {
            let flags = arg.trim_start_matches('-');
            flags.contains('r') || flags.contains('R') || *arg == "--recursive"
        }),
        "remove-item" | "ri" => args.iter().any(|arg| *arg == "-recurse" || *arg == "-r"),
        "del" | "erase" | "rmdir" | "rd" => args.contains(&"/s"),
        _ => false,
    }
}

fn is_repository_wide_formatter(tokens: &[&str]) -> bool {
    let lower = tokens.join(" ");
    if lower.starts_with("cargo fmt") && !lower.contains("--check") {
        return true;
    }
    if lower.starts_with("rustfmt ") && !lower.contains("--check") {
        return true;
    }
    if (has_token_sequence(tokens, &["bun", "run", "format"])
        || has_token_sequence(tokens, &["npm", "run", "format"])
        || has_token_sequence(tokens, &["pnpm", "run", "format"])
        || has_token_sequence(tokens, &["pnpm", "format"])
        || has_token_sequence(tokens, &["yarn", "format"]))
        && !lower.contains("--check")
    {
        return true;
    }
    if lower.contains("prettier") && (lower.contains("--write") || lower.contains(" -w")) {
        return true;
    }
    if lower.contains("eslint") && lower.contains("--fix") {
        return true;
    }
    lower.starts_with("go fmt ./...") || lower.starts_with("dotnet format")
}

fn has_token_sequence(tokens: &[&str], expected: &[&str]) -> bool {
    tokens.windows(expected.len()).any(|window| window == expected)
}

#[cfg(test)]
#[path = "safety_test.rs"]
mod safety_test;
