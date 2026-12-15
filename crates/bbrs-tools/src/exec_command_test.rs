use super::*;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use bbrs_process::{ProcessManager, ProcessManagerConfig};
    use serde_json::json;

    #[tokio::test]
    async fn execute_echo_returns_stdout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({"cmd": "echo hello_exec_command"});
        let result = tool.execute(input).await;
        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(result.content.contains("hello_exec_command"));
    }

    #[tokio::test]
    async fn execute_invalid_command_returns_error() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({"cmd": "nonexistent_command_xyz_123"});
        let result = tool.execute(input).await;
        assert!(result.is_error);
    }

    #[tokio::test]
    async fn explicit_background_job_is_available_for_output_and_stop() {
        let manager = Arc::new(ProcessManager::new(ProcessManagerConfig::default()));
        let tool = ExecCommandTool::new_with_manager(std::env::temp_dir(), Vec::new(), Arc::clone(&manager));
        #[cfg(windows)]
        let cmd = "Write-Output managed_before_wait; Start-Sleep -Seconds 10";
        #[cfg(not(windows))]
        let cmd = "printf 'managed_before_wait\\n'; sleep 10";

        let running = tool.execute(json!({"cmd": cmd, "background": true})).await;

        assert!(
            !running.is_error,
            "running job should not be an error: {}",
            running.content
        );
        assert!(running.content.contains("still running"), "{}", running.content);
        let job_id = running
            .content
            .lines()
            .find_map(|line| line.strip_prefix("JOB ID: "))
            .expect("running result should include a job id")
            .to_string();

        let output_tool = crate::managed_process::ExecOutputTool::new(Arc::clone(&manager));
        let observed = output_tool
            .execute(json!({"job_id": job_id, "cursor": 0, "wait_ms": 3000}))
            .await;
        assert!(!observed.is_error, "{}", observed.content);
        assert!(observed.content.contains("managed_before_wait"), "{}", observed.content);

        let stop_tool = crate::managed_process::ExecStopTool::new(manager);
        let stopped = stop_tool.execute(json!({"job_id": job_id})).await;
        assert!(!stopped.is_error, "{}", stopped.content);
        assert!(stopped.content.contains("Command stopped"), "{}", stopped.content);
        assert_eq!(
            stopped.content.matches("JOB ID:").count(),
            1,
            "stop result should include one job id label: {}",
            stopped.content
        );
    }

    #[tokio::test]
    async fn legacy_timeout_field_does_not_terminate_command() {
        let manager = Arc::new(ProcessManager::new(ProcessManagerConfig::default()));
        let tool = ExecCommandTool::new_with_manager(std::env::temp_dir(), Vec::new(), Arc::clone(&manager));
        #[cfg(windows)]
        let cmd = "Start-Sleep -Seconds 5";
        #[cfg(not(windows))]
        let cmd = "sleep 5";

        let result = tool
            .execute(json!({"cmd": cmd, "background": true, "timeout": 50}))
            .await;

        assert!(!result.is_error, "{}", result.content);
        assert!(result.content.contains("still running"), "{}", result.content);
        let job_id = result
            .content
            .lines()
            .find_map(|line| line.strip_prefix("JOB ID: "))
            .expect("running result should include a job id");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let snapshot = manager
            .output(job_id, Some(0), std::time::Duration::ZERO)
            .await
            .expect("job should remain observable");
        assert_eq!(snapshot.status, bbrs_process::JobStatus::Running);
        manager.stop(job_id).expect("job should still be managed");
    }

    #[tokio::test]
    async fn foreground_command_streams_host_updates_before_final_result() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let updates = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&updates);
        let callback: ToolUpdateCallback = Arc::new(move |text| {
            captured
                .lock()
                .expect("update buffer mutex should not be poisoned")
                .push(text.to_string());
        });
        #[cfg(windows)]
        let cmd = "Write-Output foreground_live_update; Start-Sleep -Milliseconds 500";
        #[cfg(not(windows))]
        let cmd = "printf 'foreground_live_update\\n'; sleep 1";

        let result = tool
            .execute_with_update(json!({"cmd": cmd}), Some(callback))
            .await
            .result;

        assert!(!result.is_error, "{}", result.content);
        assert!(result.content.contains("foreground_live_update"), "{}", result.content);
        let captured = updates.lock().expect("update buffer mutex should not be poisoned");
        assert!(
            captured.iter().any(|text| text.contains("foreground_live_update")),
            "host updates were: {captured:?}"
        );
    }

    #[tokio::test]
    async fn progress_redraws_are_collapsed_for_host_and_final_result() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let updates = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&updates);
        let callback: ToolUpdateCallback = Arc::new(move |text| {
            captured
                .lock()
                .expect("update buffer mutex should not be poisoned")
                .push(text.to_string());
        });
        #[cfg(windows)]
        let cmd = r#"[Console]::Out.Write("first frame`rsecond frame`rfinal frame`n")"#;
        #[cfg(not(windows))]
        let cmd = r#"printf 'first frame\rsecond frame\rfinal frame\n'"#;

        let result = tool
            .execute_with_update(json!({"cmd": cmd}), Some(callback))
            .await
            .result;

        assert!(!result.is_error, "{}", result.content);
        assert!(result.content.contains("final frame"), "{}", result.content);
        assert!(!result.content.contains("first frame"), "{}", result.content);
        assert!(!result.content.contains("second frame"), "{}", result.content);
        let captured = updates.lock().expect("update buffer mutex should not be poisoned");
        let streamed = captured.join("");
        assert!(streamed.contains("final frame"), "host updates were: {captured:?}");
        assert!(!streamed.contains("first frame"), "host updates were: {captured:?}");
        assert!(!streamed.contains("second frame"), "host updates were: {captured:?}");
    }

    #[tokio::test]
    async fn aborting_foreground_call_terminates_process_tree() {
        let directory = tempfile::tempdir().expect("temp directory should be created");
        let marker = directory.path().join("cancelled_command_survived.txt");
        #[cfg(windows)]
        let (cmd, expected_marker) = {
            let marker = marker.to_string_lossy().replace('\'', "''");
            (
                format!(
                    "Write-Output cancellation_probe_started; Start-Sleep -Seconds 2; Set-Content -LiteralPath '{marker}' -Value survived"
                ),
                marker,
            )
        };
        #[cfg(not(windows))]
        let marker_literal = marker.to_string_lossy();
        #[cfg(not(windows))]
        let (cmd, expected_marker) = (
            format!(
                "printf 'cancellation_probe_started\\n'; sleep 2; printf survived > '{}'",
                marker_literal
            ),
            marker_literal.to_string(),
        );

        let tool = Arc::new(ExecCommandTool::new(directory.path().to_path_buf()));
        let started = Arc::new(tokio::sync::Notify::new());
        let callback_started = Arc::clone(&started);
        let callback: ToolUpdateCallback = Arc::new(move |_| {
            callback_started.notify_one();
        });
        let task = tokio::spawn({
            let tool = Arc::clone(&tool);
            async move { tool.execute_with_update(json!({"cmd": cmd}), Some(callback)).await }
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
            .await
            .expect("command should emit its startup marker");
        task.abort();
        let _aborted = task.await;

        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        assert!(
            !marker.exists(),
            "cancelled foreground command continued and created {expected_marker}"
        );
    }

    #[tokio::test]
    async fn execute_respects_cwd() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cwd_proof.txt"), "proof").unwrap();
        let tool = ExecCommandTool::new(dir.path().to_path_buf());
        let cmd = if cfg!(windows) {
            "type cwd_proof.txt"
        } else {
            "cat cwd_proof.txt"
        };
        let input = json!({"cmd": cmd});
        let result = tool.execute(input).await;
        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(
            result.content.contains("proof"),
            "ExecCommandTool should execute in injected cwd, got: {}",
            result.content
        );
    }

    #[tokio::test]
    async fn execute_injects_runtime_env() {
        let tool = ExecCommandTool::new_with_env(
            std::env::temp_dir(),
            vec![("BBRS_RUNTIME_ENV_TEST".to_string(), "exec-env-value".to_string())],
        );
        #[cfg(windows)]
        let input = json!({"cmd": "Write-Output $env:BBRS_RUNTIME_ENV_TEST", "shell": "powershell"});
        #[cfg(not(windows))]
        let input = json!({"cmd": "printf '%s' \"$BBRS_RUNTIME_ENV_TEST\"", "shell": "sh"});

        let result = tool.execute(input).await;

        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(result.content.contains("exec-env-value"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_python_command_completes_in_shell() {
        use tokio::process::Command;

        if Command::new("python").arg("--version").output().await.is_err() {
            return;
        }
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({
            "cmd": "python -c \"print('exec_python_ok')\"",
            "max_runtime_ms": 5000
        });

        let result = tool.execute(input).await;

        assert!(!result.is_error, "python command failed: {}", result.content);
        assert!(result.content.contains("exec_python_ok"));
    }

    #[tokio::test]
    async fn execute_timeout_preserves_stdout_emitted_before_timeout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        #[cfg(windows)]
        let cmd = "Write-Output bbrs_stdout_before_timeout; Start-Sleep -Seconds 5";
        #[cfg(not(windows))]
        let cmd = "printf 'bbrs_stdout_before_timeout\\n'; sleep 5";
        let input = json!({
            "cmd": cmd,
            "max_runtime_ms": 3000
        });

        let result = tool.execute(input).await;

        assert!(result.is_error, "timeout should be an error: {}", result.content);
        assert!(
            result.content.contains("Command timed out after 3000ms"),
            "timeout message missing: {}",
            result.content
        );
        assert!(
            result.content.contains("STDOUT:\n") && result.content.contains("bbrs_stdout_before_timeout"),
            "stdout emitted before timeout should be preserved, got: {}",
            result.content
        );
    }

    #[tokio::test]
    async fn execute_timeout_preserves_stderr_emitted_before_timeout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        #[cfg(windows)]
        let cmd = "[Console]::Error.WriteLine('bbrs_stderr_before_timeout'); Start-Sleep -Seconds 5";
        #[cfg(not(windows))]
        let cmd = "printf 'bbrs_stderr_before_timeout\\n' >&2; sleep 5";
        let input = json!({
            "cmd": cmd,
            "max_runtime_ms": 3000
        });

        let result = tool.execute(input).await;

        assert!(result.is_error, "timeout should be an error: {}", result.content);
        assert!(
            result.content.contains("Command timed out after 3000ms"),
            "timeout message missing: {}",
            result.content
        );
        assert!(
            result.content.contains("STDERR:\n") && result.content.contains("bbrs_stderr_before_timeout"),
            "stderr emitted before timeout should be preserved, got: {}",
            result.content
        );
    }

    #[tokio::test]
    async fn execute_timeout_omits_output_after_timeout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        #[cfg(windows)]
        let cmd = "Write-Output bbrs_before_timeout; Start-Sleep -Seconds 5; Write-Output bbrs_after_timeout";
        #[cfg(not(windows))]
        let cmd = "printf 'bbrs_before_timeout\\n'; sleep 5; printf 'bbrs_after_timeout\\n'";
        let input = json!({
            "cmd": cmd,
            "max_runtime_ms": 3000
        });

        let result = tool.execute(input).await;

        assert!(result.is_error, "timeout should be an error: {}", result.content);
        assert!(
            result.content.contains("Command timed out after 3000ms"),
            "timeout message missing: {}",
            result.content
        );
        assert!(
            result.content.contains("bbrs_before_timeout"),
            "output emitted before timeout should be preserved, got: {}",
            result.content
        );
        assert!(
            !result.content.contains("bbrs_after_timeout"),
            "output after timeout should not be present, got: {}",
            result.content
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn execute_powershell_write_output_returns_stdout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({
            "cmd": "Write-Output bbrs_powershell_stdout_probe",
            "shell": "powershell"
        });

        let result = tool.execute(input).await;

        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(
            result.content.contains("STDOUT:\n") && result.content.contains("bbrs_powershell_stdout_probe"),
            "PowerShell stdout should be preserved, got: {}",
            result.content
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn execute_powershell_echo_quoted_message_returns_stdout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({
            "cmd": "echo \"message\"",
            "shell": "powershell"
        });

        let result = tool.execute(input).await;

        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(
            result.content.contains("STDOUT:\n") && result.content.contains("message"),
            "PowerShell quoted echo stdout should be preserved, got: {}",
            result.content
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn execute_cmd_echo_returns_stdout() {
        let tool = ExecCommandTool::new(std::env::temp_dir());
        let input = json!({
            "cmd": "echo bbrs_cmd_stdout_probe",
            "shell": "cmd"
        });

        let result = tool.execute(input).await;

        assert!(!result.is_error, "unexpected error: {}", result.content);
        assert!(
            result.content.contains("STDOUT:\n") && result.content.contains("bbrs_cmd_stdout_probe"),
            "cmd stdout should be preserved, got: {}",
            result.content
        );
    }
}
