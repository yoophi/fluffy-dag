#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod application;
mod domain;
mod inbound;
mod infrastructure;

use application::DocumentWindows;
use inbound::drafts::{self, Drafts};
use inbound::history::{self, History};
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem, Submenu, WINDOW_SUBMENU_ID},
    AppHandle, Emitter, Listener, Manager, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use workbench_desktop_client::AgentWindows;

/// A window is named after its document; agents address it by its id, which the header shows.
fn document_window_title(title: Option<&str>) -> String {
    title
        .filter(|title| !title.is_empty())
        .unwrap_or("제목 없는 문서")
        .to_owned()
}

/// `draft` is the kept work the window loads instead of the starter document.
fn open_document_window(app: &AppHandle, draft: Option<&str>) -> Result<String, String> {
    let windows = app.state::<Arc<DocumentWindows>>();
    let id = windows.register(|id| {
        Box::new(infrastructure::TauriNotifier {
            app: app.clone(),
            window: id.to_owned(),
        })
    });
    let mut config = app.config().app.windows[0].clone();
    config.label = id.clone();
    config.title = document_window_title(None);
    let drafts = app.state::<Drafts>();
    let opened = draft
        .map_or(Ok(()), |draft| drafts.claim(&id, draft).map(|_| ()))
        .and_then(|()| {
            WebviewWindowBuilder::from_config(app, &config)
                .and_then(|builder| builder.build())
                .map_err(|error| error.to_string())
        });
    if let Err(error) = opened {
        drafts.release(&id);
        windows.remove(&id);
        return Err(error);
    }
    Ok(id)
}

#[tauri::command]
async fn open_draft_window(app: AppHandle, id: String) -> Result<(), String> {
    open_document_window(&app, Some(&id)).map(|_| ())
}

/// Files handed to the app before its windows exist.
#[derive(Default)]
struct PendingFiles(std::sync::Mutex<Vec<std::path::PathBuf>>);

/// Opens a window that loads `path` instead of the starter document.
fn open_file_window(app: &AppHandle, path: std::path::PathBuf) {
    if let Err(error) = open_document_window(app, None).map(|id| {
        app.state::<inbound::LaunchFiles>()
            .0
            .lock()
            .unwrap()
            .insert(id, path)
    }) {
        app.dialog()
            .message(error)
            .title("문서를 열 수 없습니다")
            .show(|_| {});
    }
}

/// Lets the MCP adapter open, close and raise the app's native windows.
struct AppWindows(AppHandle);

impl AppWindows {
    fn window(&self, id: &str) -> Result<tauri::WebviewWindow, String> {
        self.0
            .get_webview_window(id)
            .ok_or_else(|| format!("Unknown window {id}"))
    }

    /// Sends `event` to the window's webview and waits for the answer it emits on the reply event.
    fn ask(
        &self,
        id: &str,
        event: &str,
        mut payload: serde_json::Value,
        wait: std::time::Duration,
    ) -> Result<String, String> {
        let reply = format!("{event}-reply-{}", uuid::Uuid::new_v4());
        payload["reply"] = reply.clone().into();
        let (send, recv) = std::sync::mpsc::sync_channel(1);
        let listener = self.0.once(reply, move |event| {
            let _ = send.send(event.payload().to_owned());
        });
        let result = self
            .0
            .emit_to(tauri::EventTarget::webview_window(id), event, payload)
            .map_err(|e| e.to_string())
            .and_then(|_| recv.recv_timeout(wait).map_err(|e| e.to_string()));
        self.0.unlisten(listener);
        result
    }
}

impl inbound::mcp_http::WindowShell for AppWindows {
    fn open(&self) -> Result<String, String> {
        open_document_window(&self.0, None)
    }
    // close, not destroy: the webview's close handler still asks before dropping unsaved changes
    fn close(&self, id: &str) -> Result<(), String> {
        self.window(id)?.close().map_err(|error| error.to_string())
    }
    fn close_one(&self, id: &str, document: &str, confirm: bool) -> Result<String, String> {
        self.ask(
            id,
            "close-window",
            serde_json::json!({"documentId":document, "confirm":confirm}),
            std::time::Duration::from_secs(5),
        )
        .map_err(|_| "Window did not acknowledge the request. Check list_windows.".into())
    }
    fn capture(&self, id: &str) -> Result<String, String> {
        let reply: serde_json::Value = serde_json::from_str(
            &self
                .ask(
                    id,
                    "capture-view",
                    serde_json::json!({}),
                    std::time::Duration::from_secs(20),
                )
                .map_err(|_| "Window did not answer the capture request.".to_string())?,
        )
        .map_err(|error| error.to_string())?;
        match reply["data"].as_str() {
            Some(png) => Ok(png.to_owned()),
            None => Err(reply["error"]
                .as_str()
                .unwrap_or("capture failed")
                .to_owned()),
        }
    }
    fn fit(&self, id: &str) -> Result<(), String> {
        self.0
            .emit_to(tauri::EventTarget::webview_window(id), "fit-view", ())
            .map_err(|error| error.to_string())
    }
    fn focus(&self, id: &str) -> Result<(), String> {
        let window = self.window(id)?;
        window
            .unminimize()
            .and_then(|_| window.show())
            .and_then(|_| window.set_focus())
            .map_err(|error| error.to_string())
    }
    fn zoom_mode(&self, id: &str, mode: &str) -> Result<(), String> {
        self.window(id)?;
        self.0
            .emit_to(tauri::EventTarget::webview_window(id), "zoom-mode", mode)
            .map_err(|error| error.to_string())
    }
}

const MCP_ADDR: &str = if cfg!(dev) {
    "127.0.0.1:7440"
} else {
    "127.0.0.1:7438"
};

#[tauri::command]
async fn open_node_link(link: String) -> Result<(), String> {
    let url = domain::parse_node_link(&link)?;
    tauri::async_runtime::spawn_blocking(move || open::that_detached(url.as_str()))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(inbound::LaunchFiles::default())
        .manage(PendingFiles::default())
        .menu(|app| {
            let menu = Menu::default(app)?;
            drafts::extend_menu(app, &menu)?;
            let item = MenuItem::with_id(
                app,
                "new-document-window",
                "새 창",
                true,
                Some("CmdOrCtrl+N"),
            )?;
            if let Some(window_menu) = menu.get(WINDOW_SUBMENU_ID) {
                window_menu.as_submenu_unchecked().prepend(&item)?;
            }
            let open = MenuItem::with_id(app, "open-document", "열기…", true, Some("CmdOrCtrl+O"))?;
            let save = MenuItem::with_id(app, "save-document", "저장", true, Some("CmdOrCtrl+S"))?;
            let actions: &[&dyn tauri::menu::IsMenuItem<_>] = &[&open, &save];
            for item in menu.items()? {
                if let Some(file) = item.as_submenu() {
                    if file.text()? == "File" {
                        file.insert_items(actions, 0)?;
                        return Ok(menu);
                    }
                }
            }
            menu.prepend(&Submenu::with_items(app, "File", true, actions)?)?;
            Ok(menu)
        })
        .on_menu_event(|app, event| {
            // macOS keeps the app running without windows, so the draft list needs one to show in
            let show_drafts = event.id() == "show-drafts" && app.webview_windows().is_empty();
            drafts::on_menu(app, event.id().as_ref());
            if event.id() == "new-document-window" || show_drafts {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = open_document_window(&app, None) {
                        app.dialog()
                            .message(error)
                            .title("새 창을 열 수 없습니다")
                            .show(|_| {});
                    }
                });
            } else if matches!(event.id().as_ref(), "open-document" | "save-document") {
                // the focused window runs the same code as its toolbar's 열기 and 저장
                if let Some(window) = app
                    .webview_windows()
                    .into_values()
                    .find(|window| window.is_focused().unwrap_or(false))
                {
                    let _ = app.emit_to(
                        tauri::EventTarget::webview_window(window.label()),
                        "document-action",
                        event.id().as_ref(),
                    );
                }
            }
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::Destroyed) {
                window
                    .state::<Arc<DocumentWindows>>()
                    .remove(window.label());
                window.state::<AgentWindows>().retire(window.label());
                window.state::<Drafts>().release(window.label());
            }
        })
        .setup(|app| {
            let windows = Arc::new(DocumentWindows::default());
            app.manage(windows.clone());
            app.manage(Drafts::new(app.handle())?);
            app.manage(History::new(app.handle(), |version| {
                serde_json::from_value::<infrastructure::DocumentData>(version.clone())
                    .is_ok_and(|data| domain::Dag::from(data).validate().is_ok())
            })?);
            let router = inbound::mcp_http::router(windows, AppWindows(app.handle().clone()));

            // bind here so a busy port fails the launch loudly instead of leaving a dead MCP endpoint
            // FLUFFY_DAG_MCP_ADDR moves it, for a second copy of the app or the smoke test
            let address = std::env::var("FLUFFY_DAG_MCP_ADDR")
                .or_else(|_| std::env::var("PROMPT_DAG_MCP_ADDR"))
                .unwrap_or_else(|_| MCP_ADDR.into());
            let listener =
                std::net::TcpListener::bind(&inbound::mcp_http::loopback(&address)?[..])?;
            listener.set_nonblocking(true)?;
            app.manage(inbound::agent::McpUrl(format!(
                "http://{}/mcp",
                listener.local_addr()?
            )));
            app.manage(inbound::agent::agent_windows(app.handle())?);
            // a launch from Finder or `open -a` delivers its files before setup; open those instead of the starter
            let files = std::mem::take(&mut *app.state::<PendingFiles>().0.lock().unwrap());
            if files.is_empty() {
                open_document_window(app.handle(), None)?;
            }
            for path in files {
                open_file_window(app.handle(), path);
            }
            tauri::async_runtime::spawn(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(listener, router).await.unwrap();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_node_link,
            open_draft_window,
            drafts::keep_draft,
            drafts::drop_draft,
            drafts::release_draft,
            drafts::list_drafts,
            drafts::claim_draft,
            drafts::bound_draft,
            drafts::discard_draft,
            history::open_history,
            history::bind_history,
            history::record_history,
            history::list_history,
            history::read_history,
            history::forget_history,
            inbound::open_dag,
            inbound::launch_dag,
            inbound::save_dag,
            inbound::save_share_copy,
            inbound::save_png,
            inbound::live_dag,
            inbound::sync_dag,
            inbound::switch_dag,
            inbound::get_run_state,
            inbound::set_run_mode,
            inbound::templates,
            inbound::agent::agent_connection,
            inbound::agent::mcp_url
        ])
        .build(tauri::generate_context!())
        .expect("failed to build fluffy-dag")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &_event {
                let paths = urls.iter().filter_map(|url| url.to_file_path().ok());
                if _app.try_state::<Arc<DocumentWindows>>().is_some() {
                    paths.for_each(|path| open_file_window(_app, path));
                } else {
                    _app.state::<PendingFiles>().0.lock().unwrap().extend(paths);
                }
            }
            if matches!(_event, tauri::RunEvent::Exit) {
                tauri::async_runtime::block_on(_app.state::<AgentWindows>().shutdown());
            }
            // macOS apps outlive their last window, so close_all_windows leaves the MCP endpoint and menu up
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = _event
            {
                api.prevent_exit();
            }
        });
}
