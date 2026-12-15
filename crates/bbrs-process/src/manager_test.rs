use super::*;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::process::Command;
    use tokio::time::{Instant as TokioInstant, timeout_at};

    use super::{JobStatus, OutputStore, OutputStream, ProcessManager, ProcessManagerConfig, StartOptions};

    #[tokio::test]
    async fn wait_deadline_returns_running_without_killing_process() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "Write-Output before_wait; Start-Sleep -Seconds 1; Write-Output after_wait",
                    "printf 'before_wait\\n'; sleep 1; printf 'after_wait\\n'",
                ),
                StartOptions::default(),
            )
            .expect("job should start");

        let running = manager
            .wait(&job_id, Duration::from_millis(100))
            .await
            .expect("running snapshot should be available");
        assert_eq!(running.status, JobStatus::Running);

        let finished = wait_terminal(&manager, &job_id).await;
        assert_eq!(finished.status, JobStatus::Completed { exit_code: Some(0) });
        let stdout = combined(&finished, OutputStream::Stdout);
        assert!(stdout.contains("after_wait"), "stdout was: {stdout}");
    }

    #[tokio::test]
    async fn cancelling_a_wait_does_not_cancel_the_process() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "Start-Sleep -Seconds 1; Write-Output survived_cancelled_wait",
                    "sleep 1; printf 'survived_cancelled_wait\\n'",
                ),
                StartOptions::default(),
            )
            .expect("job should start");

        let cancelled = timeout_at(
            TokioInstant::now() + Duration::from_millis(50),
            manager.wait(&job_id, Duration::from_secs(5)),
        )
        .await;
        assert!(cancelled.is_err(), "the observation future should be cancelled");

        let finished = wait_terminal(&manager, &job_id).await;
        assert_eq!(finished.status, JobStatus::Completed { exit_code: Some(0) });
        assert!(
            combined(&finished, OutputStream::Stdout).contains("survived_cancelled_wait"),
            "process should finish normally after its waiter is dropped"
        );
    }

    #[tokio::test]
    async fn managed_commands_receive_closed_stdin() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "$value = [Console]::In.ReadToEnd(); Write-Output 'stdin_closed_probe'",
                    "cat; printf 'stdin_closed_probe\\n'",
                ),
                StartOptions::default(),
            )
            .expect("job should start");

        let finished = wait_terminal(&manager, &job_id).await;

        assert_eq!(finished.status, JobStatus::Completed { exit_code: Some(0) });
        assert!(
            combined(&finished, OutputStream::Stdout).contains("stdin_closed_probe"),
            "command waiting for stdin should receive EOF instead of blocking"
        );
    }

    #[tokio::test]
    async fn hard_timeout_terminates_and_preserves_prior_output() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "Write-Output before_deadline; Start-Sleep -Seconds 5; Write-Output after_deadline",
                    "printf 'before_deadline\\n'; sleep 5; printf 'after_deadline\\n'",
                ),
                StartOptions {
                    hard_timeout: Some(Duration::from_millis(1500)),
                },
            )
            .expect("job should start");

        let finished = wait_terminal(&manager, &job_id).await;
        assert_eq!(finished.status, JobStatus::TimedOut);
        let stdout = combined(&finished, OutputStream::Stdout);
        assert!(stdout.contains("before_deadline"), "stdout was: {stdout}");
        assert!(!stdout.contains("after_deadline"), "stdout was: {stdout}");
    }

    #[tokio::test]
    async fn explicit_stop_terminates_process() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "Write-Output before_stop; Start-Sleep -Seconds 5; Write-Output after_stop",
                    "printf 'before_stop\\n'; sleep 5; printf 'after_stop\\n'",
                ),
                StartOptions::default(),
            )
            .expect("job should start");

        manager.stop(&job_id).expect("stop should be accepted");
        let finished = wait_terminal(&manager, &job_id).await;

        assert_eq!(finished.status, JobStatus::Stopped);
        let stdout = combined(&finished, OutputStream::Stdout);
        assert!(!stdout.contains("after_stop"), "stdout was: {stdout}");
    }

    #[tokio::test]
    async fn incremental_output_survives_completion() {
        let manager = test_manager();
        let job_id = manager
            .start(
                process(
                    "Write-Output first_chunk; Start-Sleep -Seconds 1; Write-Output second_chunk",
                    "printf 'first_chunk\\n'; sleep 1; printf 'second_chunk\\n'",
                ),
                StartOptions::default(),
            )
            .expect("job should start");

        let first = wait_for_text(&manager, &job_id, None, "first_chunk").await;
        assert_eq!(first.status, JobStatus::Running);
        let cursor = first.next_cursor;

        wait_for_text(&manager, &job_id, Some(cursor), "second_chunk").await;
        let final_snapshot = wait_terminal(&manager, &job_id).await;
        assert_eq!(final_snapshot.status, JobStatus::Completed { exit_code: Some(0) });

        let replay = manager
            .snapshot(&job_id, None)
            .expect("completed output should remain readable");
        let stdout = combined(&replay, OutputStream::Stdout);
        assert!(stdout.contains("first_chunk"), "stdout was: {stdout}");
        assert!(stdout.contains("second_chunk"), "stdout was: {stdout}");
    }

    #[test]
    fn output_store_reports_and_omits_expired_output() {
        let mut store = OutputStore::new(8);
        store.append(OutputStream::Stdout, b"123456".to_vec());
        store.append(OutputStream::Stderr, b"abcdef".to_vec());

        let (chunks, next, earliest, truncated, has_more) =
            store.read(Some(0), 1024).expect("cursor zero should be readable");
        assert!(truncated);
        assert_eq!(earliest, 4);
        assert_eq!(next, 12);
        assert!(!has_more);
        assert_eq!(chunks.iter().map(|chunk| chunk.bytes.len()).sum::<usize>(), 8);

        let (fresh_chunks, _, _, fresh_truncated, fresh_has_more) =
            store.read(Some(next), 1024).expect("current cursor should be readable");
        assert!(!fresh_truncated);
        assert!(!fresh_has_more);
        assert!(fresh_chunks.is_empty());

        let (page, page_cursor, _, page_truncated, page_has_more) = store
            .read(Some(earliest), 3)
            .expect("retained output should be readable in pages");
        assert!(!page_truncated);
        assert!(page_has_more);
        assert_eq!(page_cursor, 7);
        assert_eq!(page.iter().map(|chunk| chunk.bytes.len()).sum::<usize>(), 3);
    }

    fn test_manager() -> ProcessManager {
        ProcessManager::new(ProcessManagerConfig {
            max_jobs: 8,
            max_output_bytes: 64 * 1024,
            max_snapshot_bytes: 16 * 1024,
            completed_retention: Duration::from_secs(30),
            post_process_drain: Duration::from_millis(100),
        })
    }

    async fn wait_terminal(manager: &ProcessManager, job_id: &str) -> super::JobSnapshot {
        for _ in 0..20 {
            let snapshot = manager
                .wait(job_id, Duration::from_millis(200))
                .await
                .expect("job should still be retained");
            if snapshot.status.is_terminal() {
                return snapshot;
            }
        }
        panic!("job {job_id} did not finish");
    }

    async fn wait_for_text(
        manager: &ProcessManager,
        job_id: &str,
        cursor: Option<u64>,
        expected: &str,
    ) -> super::JobSnapshot {
        let mut cursor = cursor;
        for _ in 0..20 {
            let snapshot = manager
                .output(job_id, cursor, Duration::from_millis(200))
                .await
                .expect("job output should be readable");
            if combined(&snapshot, OutputStream::Stdout).contains(expected) {
                return snapshot;
            }
            cursor = Some(snapshot.next_cursor);
        }
        panic!("job {job_id} did not emit {expected}");
    }

    fn combined(snapshot: &super::JobSnapshot, stream: OutputStream) -> String {
        let bytes = snapshot
            .output
            .iter()
            .filter(|chunk| chunk.stream == stream)
            .flat_map(|chunk| chunk.bytes.clone())
            .collect::<Vec<_>>();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[cfg(windows)]
    fn process(windows_script: &str, _unix_script: &str) -> Command {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", windows_script]);
        command
    }

    #[cfg(not(windows))]
    fn process(_windows_script: &str, unix_script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", unix_script]);
        command
    }
}
