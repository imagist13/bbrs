use bbrs_sandbox::{SandboxState, WorkspaceSandbox};

use crate::cli::SandboxAction;

pub(crate) async fn run(action: SandboxAction) -> anyhow::Result<()> {
    match action {
        SandboxAction::Status { root } => {
            let sandbox = WorkspaceSandbox::open(&root)?;
            let diff = sandbox.diff()?;
            println!("state: {:?}", sandbox.state());
            println!("source: {}", sandbox.source_root().display());
            println!("workspace: {}", sandbox.workspace_root().display());
            println!("baseline files: {}", sandbox.baseline().files.len());
            println!("verification: {:?}", sandbox.verification_state()?);
            println!("changed files: {}", diff.changes.len());
            for change in diff.changes {
                println!("  {:?} {}", change.kind, change.path);
            }
        }
        SandboxAction::Diff { root } => {
            let sandbox = WorkspaceSandbox::open(&root)?;
            let diff = sandbox.diff()?;
            println!("state: {:?}", sandbox.state());
            println!("changed files: {}", diff.changes.len());
            print!("{}", diff.patch);
        }
        SandboxAction::Apply {
            root,
            allow_unverified,
            paths,
        } => {
            let mut sandbox = WorkspaceSandbox::open(&root)?;
            if sandbox.state() != SandboxState::Active {
                anyhow::bail!("sandbox transaction is already {:?}", sandbox.state());
            }
            let plan = if allow_unverified {
                if paths.is_empty() {
                    sandbox.create_apply_plan()?
                } else {
                    sandbox.create_apply_plan_for(&paths)?
                }
            } else if paths.is_empty() {
                sandbox.create_verified_apply_plan()?
            } else {
                sandbox.create_verified_apply_plan_for(&paths)?
            };
            let report = sandbox.apply(&plan)?;
            println!(
                "applied {} path(s) to {} (plan {})",
                report.applied_paths.len(),
                sandbox.source_root().display(),
                report.plan_digest
            );
            for path in report.applied_paths {
                println!("  {path}");
            }
        }
        SandboxAction::Verify { root, command } => {
            let sandbox = WorkspaceSandbox::open(&root)?;
            let execution = sandbox.execute_os_isolated(&command)?;
            if !execution.stdout.is_empty() {
                print!("{}", execution.stdout);
            }
            if !execution.stderr.is_empty() {
                eprint!("{}", execution.stderr);
            }
            let exit_code = Some(execution.exit_code);
            let record = sandbox.record_verification(command, exit_code)?;
            if !record.success || !execution.success() {
                if let Some(reason) = execution.failure_reason() {
                    eprintln!("verification failure: {reason}");
                }
                anyhow::bail!("verification failed with exit code {:?}", record.exit_code);
            }
            println!("verified revision {}", record.revision);
        }
        SandboxAction::Reset { root } => {
            let sandbox = WorkspaceSandbox::open(&root)?;
            sandbox.reset_workspace()?;
            println!("reset {} to baseline", sandbox.workspace_root().display());
        }
        SandboxAction::Discard { root } => {
            let sandbox = WorkspaceSandbox::open(&root)?;
            let sandbox_root = sandbox.root().to_path_buf();
            sandbox.discard()?;
            println!("discarded {}", sandbox_root.display());
        }
    }
    Ok(())
}
