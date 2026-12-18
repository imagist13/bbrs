use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detect_shell_kind_recognizes_supported_shells() {
        assert_eq!(detect_shell_kind("bash"), Some(ShellKind::Bash));
        assert_eq!(detect_shell_kind("bash.exe"), Some(ShellKind::Bash));
        assert_eq!(detect_shell_kind("/bin/zsh"), Some(ShellKind::Zsh));
        assert_eq!(detect_shell_kind("/bin/sh"), Some(ShellKind::Sh));
        assert_eq!(detect_shell_kind("pwsh"), Some(ShellKind::PowerShell));
        assert_eq!(detect_shell_kind("powershell.exe"), Some(ShellKind::PowerShell));
        assert_eq!(
            detect_shell_kind(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
            Some(ShellKind::PowerShell)
        );
        assert_eq!(detect_shell_kind("cmd.exe"), Some(ShellKind::Cmd));
        assert_eq!(detect_shell_kind("fish"), None);
        assert_eq!(detect_shell_kind("nu"), None);
    }

    #[test]
    fn detect_shell_kind_recognizes_unicode_paths() {
        assert_eq!(detect_shell_kind(r"C:\用户\工具\pwsh.exe"), Some(ShellKind::PowerShell));
    }

    #[test]
    fn derive_exec_args_uses_shell_specific_flags() {
        let bash = ResolvedShell::new(ShellKind::Bash, PathBuf::from("/bin/bash"));
        assert_eq!(bash.derive_exec_args("echo ok", false), vec!["-c", "echo ok"]);
        assert_eq!(bash.derive_exec_args("echo ok", true), vec!["-lc", "echo ok"]);

        let powershell = ResolvedShell::new(ShellKind::PowerShell, PathBuf::from("pwsh"));
        let wrapped = wrap_powershell_script("Write-Output ok");
        assert_eq!(
            powershell.derive_exec_args("Write-Output ok", false),
            vec!["-NoProfile", "-Command", wrapped.as_str()]
        );

        let cmd = ResolvedShell::new(ShellKind::Cmd, PathBuf::from("cmd.exe"));
        assert_eq!(cmd.derive_exec_args("echo ok", false), vec!["/C", "echo ok"]);
    }

    #[tokio::test]
    async fn shell_command_runs_echo() {
        let cwd = tempfile::tempdir().expect("temp directory");
        let shell = default_shell();
        let output = run_shell(&shell, "echo hello", cwd.path(), Vec::new())
            .await
            .expect("shell_command failed");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("hello"));
    }

    #[tokio::test]
    async fn shell_command_builder_allows_env_and_cwd() {
        let tmp = tempfile::tempdir().expect("temp directory");
        let shell = default_shell();
        let cmd_str = match shell.kind {
            ShellKind::PowerShell => "Write-Output $env:MY_VAR",
            ShellKind::Cmd => "echo %MY_VAR%",
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Sh => "echo $MY_VAR",
        };
        let output = run_shell(
            &shell,
            cmd_str,
            tmp.path(),
            vec![("MY_VAR".to_string(), "test_value".to_string())],
        )
        .await
        .expect("builder failed");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("test_value"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_powershell_native_stderr_pipeline_preserves_exit_zero() {
        let shell = ResolvedShell::new(ShellKind::PowerShell, PathBuf::from("powershell.exe"));
        let script = r#"cmd /c "echo native_stderr_probe 1>&2 & exit /b 0" 2>&1 | Select-Object -First 5"#;

        let cwd = tempfile::tempdir().expect("temp directory");
        let output = run_shell(&shell, script, cwd.path(), Vec::new())
            .await
            .expect("PowerShell command should start");

        assert!(
            output.exit_code == Some(0),
            "native stderr from a successful command must not fail the wrapper; status={:?}, stderr={}",
            output.exit_code,
            String::from_utf8_lossy(&output.stderr)
        );
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(combined.contains("native_stderr_probe"), "output was: {combined}");

        let native_failure = run_shell(&shell, r#"cmd /c "exit /b 7""#, cwd.path(), Vec::new())
            .await
            .expect("PowerShell command should start");
        assert_eq!(native_failure.exit_code, Some(7));

        let powershell_failure = run_shell(&shell, "Write-Error 'powershell_failure_probe'", cwd.path(), Vec::new())
            .await
            .expect("PowerShell command should start");
        assert_eq!(powershell_failure.exit_code, Some(1));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn shell_command_builder_defaults_captured_python_output_to_utf8() {
        let shell = default_shell();
        let command = match shell.kind {
            ShellKind::PowerShell => "Write-Output $env:PYTHONIOENCODING",
            ShellKind::Cmd => "echo %PYTHONIOENCODING%",
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Sh => "printf '%s' \"$PYTHONIOENCODING\"",
        };

        let cwd = tempfile::tempdir().expect("temp directory");
        let output = run_shell(&shell, command, cwd.path(), Vec::new())
            .await
            .expect("shell failed");

        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "utf-8");
    }

    async fn run_shell(
        shell: &ResolvedShell,
        command: &str,
        cwd: &Path,
        env: Vec<(String, String)>,
    ) -> Result<bbrs_sandbox::bbrs::WorkspaceCommandResult, bbrs_sandbox::ProcessError> {
        let args = shell.derive_exec_args(command, false);
        bbrs_sandbox::bbrs::run_workspace_command(
            cwd,
            &shell.path.to_string_lossy(),
            &args,
            &env,
            Some(std::time::Duration::from_secs(30)),
        )
        .await
    }
}
