use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bbrs_agent::engine::AgentEngine;
use bbrs_agent::error::AgentError;
use bbrs_agent::output::OutputSink;
use bbrs_agent::output::terminal::TerminalSink;
use bbrs_config::config::app_config_dir;
use bbrs_sandbox::{SandboxOptions, WorkspaceSandbox};

use crate::bootstrap::{build_engine, init_logging, resolve_config};
use crate::cli::Cli;
use crate::json_stream;

/// Entry point for the default (non-subcommand) invocation: validates
/// flags, resolves config/logging, then either dispatches to JSON stream
/// mode or bootstraps a terminal engine and runs a single prompt / REPL.
pub(crate) async fn run_main_flow(cli: Cli) -> anyhow::Result<()> {
    if cli.resume.is_some() && cli.session_id.is_some() {
        anyhow::bail!("Cannot use --resume and --session-id together");
    }

    let terminal = Arc::new(TerminalSink::new(cli.no_color));
    let output: Arc<dyn OutputSink> = terminal.clone();

    let config = resolve_config(&cli)?;
    let _log_guard = init_logging(&config, cli.log_dir.as_deref(), cli.log_level.as_deref());

    let source_cwd = env::current_dir()?;
    let cwd = source_cwd.to_string_lossy().to_string();

    if cli.json_stream && cli.sandbox {
        anyhow::bail!("--sandbox is currently supported in terminal mode only");
    }
    if cli.sandbox && cli.resume.is_some() {
        anyhow::bail!("--sandbox cannot be combined with --resume");
    }

    // Branch to JSON stream mode
    if cli.json_stream {
        return json_stream::run(config, &cwd, cli.resume, cli.session_id, cli.fork_session).await;
    }

    let sandbox = if cli.sandbox {
        let sandbox_root = match cli.sandbox_root.clone() {
            Some(root) => root,
            None => default_sandbox_root()?,
        };
        Some(WorkspaceSandbox::create(
            &source_cwd,
            &sandbox_root,
            SandboxOptions::default(),
        )?)
    } else {
        None
    };
    let tool_cwd = sandbox
        .as_ref()
        .map(|sandbox| sandbox.workspace_root().to_string_lossy().to_string())
        .unwrap_or_else(|| cwd.clone());
    let runtime_env = sandbox
        .as_ref()
        .map(|sandbox| {
            let home = sandbox.home_root().to_string_lossy().to_string();
            let temp = sandbox.temp_root().to_string_lossy().to_string();
            vec![
                ("HOME".to_string(), home.clone()),
                ("USERPROFILE".to_string(), home),
                ("TMP".to_string(), temp.clone()),
                ("TEMP".to_string(), temp.clone()),
                ("TMPDIR".to_string(), temp),
            ]
        })
        .unwrap_or_default();

    let provider_name = config.provider_label.clone();
    let terminal_for_resume = terminal.clone();
    let fork_session = cli.fork_session;

    let result = build_engine(
        config,
        &tool_cwd,
        output.clone(),
        runtime_env,
        cli.resume.as_deref(),
        fork_session,
        |session| {
            let banner = if fork_session {
                format!(
                    "Forked session {} from {} ({} messages, {} model)",
                    session.id,
                    session.forked_from.as_deref().unwrap_or("?"),
                    session.messages.len(),
                    session.model
                )
            } else {
                format!(
                    "Resumed session {} ({} messages, {} model)",
                    session.id,
                    session.messages.len(),
                    session.model
                )
            };
            terminal_for_resume.formatter().session_info(&banner);
        },
    )
    .await?;
    let mut engine = result.engine;

    if cli.resume.is_none() {
        engine.init_session(&provider_name, &cwd, cli.session_id.as_deref())?;
    }

    let prompt = cli.prompt.join(" ");
    if prompt.is_empty() {
        repl_loop(&mut engine, &terminal, &output).await?;
    } else {
        let run_result = engine.run(&prompt, "").await?;
        output.emit_stream_end(
            "",
            run_result.turns,
            run_result.usage.input_tokens,
            run_result.usage.output_tokens,
            run_result.usage.cache_creation_tokens,
            run_result.usage.cache_read_tokens,
        );
    }

    engine.run_stop_hooks().await;

    for mgr in &result.mcp_managers {
        mgr.shutdown().await;
    }

    if let Some(sandbox) = sandbox {
        let root = sandbox.root().to_string_lossy();
        eprintln!();
        eprintln!("Sandbox retained at {root}");
        eprintln!("Changes were not applied to {}", sandbox.source_root().display());
        eprintln!("Inspect: bbrs sandbox diff \"{root}\"");
        eprintln!("Apply:   bbrs sandbox apply \"{root}\" [PATH ...]");
        eprintln!("Discard: bbrs sandbox discard \"{root}\"");
    }

    Ok(())
}

fn default_sandbox_root() -> anyhow::Result<PathBuf> {
    let base = app_config_dir().ok_or_else(|| anyhow::anyhow!("could not resolve the bbrs config directory"))?;
    let millis = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    Ok(base
        .join("sandboxes")
        .join(format!("run-{millis}-{}", std::process::id())))
}

async fn repl_loop(
    engine: &mut AgentEngine,
    terminal: &Arc<TerminalSink>,
    output: &Arc<dyn OutputSink>,
) -> anyhow::Result<()> {
    use std::io::{self, BufRead};

    loop {
        terminal.formatter().repl_prompt();

        let mut input = String::new();
        io::stdin().lock().read_line(&mut input)?;
        let input = input.trim();

        if input.is_empty() {
            break;
        }

        match engine.run(input, "").await {
            Ok(result) => {
                if result.turns > 0 {
                    output.emit_stream_end(
                        "",
                        result.turns,
                        result.usage.input_tokens,
                        result.usage.output_tokens,
                        result.usage.cache_creation_tokens,
                        result.usage.cache_read_tokens,
                    );
                }
            }
            Err(AgentError::UserAborted) => break,
            Err(e) => {
                output.emit_error(&e.to_string());
            }
        }
    }

    Ok(())
}
