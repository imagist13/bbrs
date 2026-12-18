use std::collections::HashMap;

use bbrs_mcp::protocol::JsonRpcRequest;
use bbrs_mcp::transport::McpTransport;
use bbrs_mcp::transport::stdio::StdioTransport;

#[tokio::test]
async fn stdio_transport_round_trips_through_sandboxed_server() {
    #[cfg(windows)]
    let script = "while (($line = [Console]::In.ReadLine()) -ne $null) { [Console]::Out.WriteLine($line); [Console]::Out.Flush() }";
    #[cfg(not(windows))]
    let script = "while IFS= read -r line; do printf '%s\\n' \"$line\"; done";

    let shell = bbrs_config::shell::default_shell();
    let args = shell.derive_exec_args(script, false);
    let transport = StdioTransport::spawn(&shell.path.to_string_lossy(), &args, &HashMap::new())
        .await
        .expect("sandboxed stdio server should start");

    let response = transport
        .request(&JsonRpcRequest::new(
            7,
            "sandbox_ping",
            Some(serde_json::json!({"value": 42})),
        ))
        .await
        .expect("sandboxed stdio server should echo a response");
    assert_eq!(response.id, Some(7));

    transport.close().await.expect("server should stop cleanly");
}
