//! Connection to the Agentic Workbench server, which runs the ACP agents.

use std::path::Path;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use workbench_desktop_client::{AgentWindows, WindowConnection};

pub fn agent_windows(app: &AppHandle) -> tauri::Result<AgentWindows> {
    Ok(AgentWindows::new(
        &app.path().data_dir()?,
        tauri::async_runtime::handle().inner().clone(),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../vendor/agentic-workspace/target"),
        1427,
    ))
}

#[tauri::command]
pub async fn agent_connection(
    window: WebviewWindow,
    state: State<'_, AgentWindows>,
) -> Result<WindowConnection, String> {
    let url = window.url().map_err(|error| error.to_string())?;
    state.connect(window.label(), &url).await
}

/// This app's MCP endpoint, which `main` binds before any window opens.
pub struct McpUrl(pub String);

/// The URL an agent session uses to reach this app's MCP server.
#[tauri::command]
pub fn mcp_url(state: State<'_, McpUrl>) -> Option<String> {
    Some(state.0.clone())
}
