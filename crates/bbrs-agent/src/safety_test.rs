use super::*;

#[test]
fn blocks_commands_that_can_discard_user_work() {
    for command in [
        "git checkout -- tui/src/ui/App.tsx",
        "cd repo; git restore file.ts",
        "git reset --hard",
        "git clean -fd",
        "git stash pop",
        "git switch other-branch",
        "git push origin main --force",
        "git branch -D old",
    ] {
        assert_eq!(
            assess_command(command),
            Some(SafetyViolation::DestructiveGit),
            "{command}"
        );
    }
}

#[test]
fn blocks_recursive_deletion_and_repository_formatters() {
    assert_eq!(
        assess_command("Remove-Item -LiteralPath D:\\repo\\src -Recurse -Force"),
        Some(SafetyViolation::DestructiveFilesystem)
    );
    assert_eq!(
        assess_command("rm -rf target"),
        Some(SafetyViolation::DestructiveFilesystem)
    );
    assert_eq!(
        assess_command("bun run format"),
        Some(SafetyViolation::RepositoryWideFormatter)
    );
    assert_eq!(
        assess_command("cargo fmt --all"),
        Some(SafetyViolation::RepositoryWideFormatter)
    );
    assert_eq!(
        assess_command("npx prettier --write ."),
        Some(SafetyViolation::RepositoryWideFormatter)
    );
}

#[test]
fn blocks_shell_file_rewrites_that_bypass_edit_transactions() {
    for command in [
        "Get-Content -Raw src/App.tsx | Set-Content src/App.tsx",
        "sed -i 's/foo/bar/' src/App.tsx",
        "printf 'changed\\n' > src/App.tsx",
        "bun -e \"require('fs').writeFileSync('src/App.tsx', 'changed')\"",
        "python -c \"open('src/App.tsx', 'w').write('changed')\"",
    ] {
        assert_eq!(
            assess_command(command),
            Some(SafetyViolation::ShellFileRewrite),
            "{command}"
        );
    }
}

#[test]
fn allows_read_only_checks_and_scoped_development_commands() {
    for command in [
        "git status --short",
        "git diff -- tui/src/ui/App.tsx",
        "cargo fmt --all -- --check",
        "bun run lint",
        "bunx vitest run tests/example.test.ts",
        "cargo test -p bbrs-agent",
        "pnpm run format:check",
        "cargo test -p bbrs-agent 2>&1",
    ] {
        assert_eq!(assess_command(command), None, "{command}");
    }
}
