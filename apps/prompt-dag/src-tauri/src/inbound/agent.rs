//! Connection to the Agentic Workbench server, which runs the ACP agents.

use crate::infrastructure::server_executable;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use workbench_desktop_client::{
    DesktopConnection, DesktopConnectionConfig, WindowConnection, WindowIdentity, EXIT_FLUSH_LIMIT,
};

pub struct Desktop {
    server: Arc<DesktopConnection>,
    /// Window labels are never reused within one app run, so one incarnation per run is enough.
    incarnation: String,
}

impl Desktop {
    pub fn new(app: &AppHandle) -> tauri::Result<Self> {
        Ok(Self {
            server: DesktopConnection::new(DesktopConnectionConfig {
                // The server and the provider logins are shared with Agentic Workbench.
                data_dir: app.path().data_dir()?.join("com.yoophi.agentic-workbench"),
                executable: server_executable(),
                runtime: tauri::async_runtime::handle().inner().clone(),
                shutdown_limit: EXIT_FLUSH_LIMIT,
            }),
            incarnation: uuid::Uuid::new_v4().to_string(),
        })
    }

    fn identity<'a>(&'a self, label: &'a str, origin: &'a str) -> WindowIdentity<'a> {
        WindowIdentity {
            label,
            incarnation: &self.incarnation,
            origin,
        }
    }

    /// Closes the window's bench, which ends its agent session.
    pub async fn retire(&self, label: &str) {
        let _ = self
            .server
            .retire_window(self.identity(label, "tauri://localhost"), true)
            .await;
    }

    pub async fn shutdown(&self) {
        self.server.shutdown().await;
    }
}

#[tauri::command]
pub async fn agent_connection(
    window: WebviewWindow,
    state: State<'_, Desktop>,
) -> Result<WindowConnection, String> {
    let url = window.url().map_err(|error| error.to_string())?;
    // The server checks the origin at issuance and again on each browser call.
    let origin = match (url.scheme(), url.host_str(), url.port()) {
        ("tauri", Some("localhost"), None) => "tauri://localhost",
        ("http", Some("tauri.localhost"), None) => "http://tauri.localhost",
        ("http", Some("localhost"), Some(1427)) if cfg!(debug_assertions) => {
            "http://localhost:1427"
        }
        _ => return Err("This window cannot connect to the agent server.".into()),
    };
    state
        .server
        .window_connection(state.identity(window.label(), origin))
        .await
}

/// Where this app's MCP server listens, for the agent sessions it starts.
pub struct McpAddress(pub std::net::SocketAddr);

/// The URL an agent session uses to reach this app's MCP server.
#[tauri::command]
pub fn mcp_url(address: State<'_, McpAddress>) -> String {
    format!("http://{}/mcp", address.0)
}
