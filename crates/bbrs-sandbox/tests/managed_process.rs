use std::sync::Arc;
use std::time::Duration;

use bbrs_sandbox::bbrs::workspace_builder;
use bbrs_sandbox::{JobStatus, ProcessManager, ProcessManagerConfig, StartOptions};
use tempfile::tempdir;

fn shell_command(script: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "powershell.exe".to_string(),
            vec!["-NoProfile".to_string(), "-Command".to_string(), script.to_string()],
        )
    }
    #[cfg(not(windows))]
    {
        ("sh".to_string(), vec!["-c".to_string(), script.to_string()])
    }
}

fn output_text(snapshot: &bbrs_sandbox::JobSnapshot) -> String {
    snapshot
        .output
        .iter()
        .map(|chunk| String::from_utf8_lossy(&chunk.bytes))
        .collect::<String>()
}

#[tokio::test]
async fn managed_sandbox_job_streams_incremental_output_and_completes() {
    let workspace = tempdir().unwrap();
    let sandbox = Arc::new(
        workspace_builder(workspace.path(), Some(Duration::from_secs(10)))
            .build()
            .unwrap(),
    );
    let manager = ProcessManager::new(ProcessManagerConfig::default());
    #[cfg(windows)]
    let script = "Write-Output first_line; Start-Sleep -Milliseconds 250; Write-Output second_line";
    #[cfg(not(windows))]
    let script = "printf 'first_line\\n'; sleep 0.25; printf 'second_line\\n'";
    let (program, args) = shell_command(script);

    let job_id = manager
        .start(
            sandbox,
            &program,
            &args,
            StartOptions {
                hard_timeout: Some(Duration::from_secs(10)),
            },
        )
        .unwrap();

    let first = manager.output(&job_id, Some(0), Duration::from_secs(3)).await.unwrap();
    assert!(output_text(&first).contains("first_line"), "{}", output_text(&first));

    let final_snapshot = manager.wait(&job_id, Duration::from_secs(5)).await.unwrap();
    assert_eq!(final_snapshot.status, JobStatus::Completed { exit_code: Some(0) });
    let final_output = output_text(&manager.output(&job_id, None, Duration::ZERO).await.unwrap());
    assert!(final_output.contains("second_line"), "{final_output}");
}

#[tokio::test]
async fn stopping_managed_job_terminates_descendant_process_tree() {
    let workspace = tempdir().unwrap();
    let marker = workspace.path().join("descendant_survived.txt");
    let sandbox = Arc::new(
        workspace_builder(workspace.path(), Some(Duration::from_secs(20)))
            .build()
            .unwrap(),
    );
    let manager = ProcessManager::new(ProcessManagerConfig::default());

    #[cfg(windows)]
    let script = {
        let marker = marker.to_string_lossy().replace('\'', "''");
        format!(
            "$marker = '{marker}'; \
             Start-Process powershell.exe -WindowStyle Hidden -ArgumentList @('-NoProfile','-Command', \
             \"Start-Sleep -Seconds 2; Set-Content -LiteralPath '$marker' -Value survived\"); \
             Write-Output child_started; Start-Sleep -Seconds 10"
        )
    };
    #[cfg(not(windows))]
    let script = {
        let marker = marker.to_string_lossy();
        format!("(sleep 2; printf survived > '{marker}') & printf 'child_started\\n'; sleep 10")
    };
    let (program, args) = shell_command(&script);

    let job_id = manager
        .start(
            sandbox,
            &program,
            &args,
            StartOptions {
                hard_timeout: Some(Duration::from_secs(20)),
            },
        )
        .unwrap();
    let output = manager.output(&job_id, Some(0), Duration::from_secs(5)).await.unwrap();
    assert!(
        output_text(&output).contains("child_started"),
        "{}",
        output_text(&output)
    );

    manager.stop(&job_id).unwrap();
    let stopped = manager.wait(&job_id, Duration::from_secs(5)).await.unwrap();
    assert_eq!(stopped.status, JobStatus::Stopped);

    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(
        !marker.exists(),
        "a descendant survived Job termination and created {}",
        marker.display()
    );
}
