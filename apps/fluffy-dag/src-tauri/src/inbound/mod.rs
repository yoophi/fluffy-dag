pub mod agent;
pub mod drafts;
pub mod history;
pub mod mcp_http;

use crate::{
    application::{
        open_document, same_destination, save_document, DocumentStore, DocumentWindows, Prompts,
        RunState, SaveOrigin,
    },
    domain::Dag,
    infrastructure::{file_history, templates, DocumentData, FileStore},
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FilePath};

#[derive(Serialize)]
pub struct OpenedDocument {
    document: DocumentData,
    path: String,
}

/// Window tests supply a temporary YAML path while exercising the normal open/save commands.
fn document_path(pick: impl FnOnce() -> Option<FilePath>) -> Result<Option<PathBuf>, String> {
    #[cfg(feature = "window-e2e")]
    if let Some(path) = std::env::var_os("FLUFFY_DAG_E2E_DOCUMENT") {
        return Ok(Some(path.into()));
    }
    pick()
        .map(|file| file.into_path().map_err(|error| error.to_string()))
        .transpose()
}

#[tauri::command]
pub async fn open_dag(app: AppHandle) -> Result<Option<OpenedDocument>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = document_path(|| {
            app.dialog()
                .file()
                .set_title("DAG 열기")
                .add_filter("DAG 문서", &["fluffydag", "yaml", "yml", "json"])
                .blocking_pick_file()
        })?
        else {
            return Ok(None);
        };
        let document = open_document(&FileStore::new(path.clone()))?;
        Ok(Some(OpenedDocument {
            document: DocumentData::from(&document),
            path: path.to_string_lossy().into_owned(),
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Writes the canvas image the webview drew (base64 PNG) to a file the user picks. False when they cancel.
#[tauri::command]
pub async fn save_png(app: AppHandle, data: String, name: String) -> Result<bool, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = app
            .dialog()
            .file()
            .set_title("PNG로 내보내기")
            .add_filter("PNG 이미지", &["png"])
            .set_file_name(format!("{name}.png"))
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|error| error.to_string())?;
        std::fs::write(path, bytes).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The file each window opened from Finder or `open -a` should load, keyed by window label.
#[derive(Default)]
pub struct LaunchFiles(pub std::sync::Mutex<std::collections::HashMap<String, PathBuf>>);

/// Hands a window its launch file once, so a reload keeps the live document instead.
#[tauri::command]
pub fn launch_dag(
    window: tauri::WebviewWindow,
    files: tauri::State<LaunchFiles>,
) -> Result<Option<OpenedDocument>, String> {
    let Some(path) = files.0.lock().unwrap().remove(window.label()) else {
        return Ok(None);
    };
    let document = open_document(&FileStore::new(path.clone()))?;
    Ok(Some(OpenedDocument {
        document: DocumentData::from(&document),
        path: path.to_string_lossy().into_owned(),
    }))
}

#[tauri::command]
pub async fn save_dag(
    app: AppHandle,
    window: tauri::WebviewWindow,
    windows: tauri::State<'_, Arc<DocumentWindows>>,
    document_id: String,
    fork_id: String,
    history_id: String,
) -> Result<Option<SaveReceipt>, String> {
    let windows = windows.inner().clone();
    let label = window.label().to_owned();
    let origin = windows.with_target(Some(&label), Some(&document_id), |_, live| {
        Ok(live.save_origin())
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title("DAG 저장")
            .add_filter("DAG 문서", &["fluffydag", "yaml", "yml", "json"])
            .set_file_name("Untitled.fluffydag");
        if let Some(previous_path) = origin.path.as_deref().map(Path::new) {
            if let Some(name) = previous_path.file_name().and_then(|name| name.to_str()) {
                dialog = dialog.set_file_name(name);
            }
            if let Some(directory) = previous_path.parent() {
                dialog = dialog.set_directory(directory);
            }
        }

        let chosen = document_path(|| dialog.blocking_save_file())?;
        let history = chosen
            .as_deref()
            .and_then(|path| app.state::<history::History>().packed(&history_id, path));
        finish_save(
            &windows,
            &label,
            &document_id,
            &origin,
            chosen,
            &fork_id,
            history,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Writes a copy to give away: no history, and nothing about this computer or its agent session.
fn write_share_copy(path: PathBuf, current: Option<&Path>, mut dag: Dag) -> Result<(), String> {
    if current.is_some_and(|current| same_destination(current, &path)) {
        return Err("지금 편집 중인 파일입니다. 다른 이름을 고르세요.".into());
    }
    dag.workspace = None;
    // a document of its own, like a fork
    dag.document_id = None;
    dag.ensure_document_id();
    save_document(&FileStore::new(path), &dag)
}

/// False when the user cancels. The window stays with the file it has open.
#[tauri::command]
pub async fn save_share_copy(
    app: AppHandle,
    window: tauri::WebviewWindow,
    windows: tauri::State<'_, Arc<DocumentWindows>>,
    document_id: String,
) -> Result<bool, String> {
    let (dag, current) =
        windows.with_target(Some(window.label()), Some(&document_id), |_, live| {
            Ok(live.read(|state| (state.dag.clone(), state.path.clone())))
        })?;
    tauri::async_runtime::spawn_blocking(move || {
        let current = current.as_deref().map(Path::new);
        let stem = current
            .and_then(Path::file_stem)
            .and_then(|stem| stem.to_str())
            .unwrap_or("Untitled");
        let mut dialog = app
            .dialog()
            .file()
            .set_title("공유용 사본 저장")
            .add_filter("DAG 문서", &["fluffydag", "yaml", "yml", "json"])
            .set_file_name(format!("{stem} 사본.fluffydag"));
        if let Some(directory) = current.and_then(Path::parent) {
            dialog = dialog.set_directory(directory);
        }
        let Some(path) = document_path(|| dialog.blocking_save_file())? else {
            return Ok(false);
        };
        write_share_copy(path, current, dag).map(|()| true)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn finish_save(
    windows: &DocumentWindows,
    label: &str,
    document_id: &str,
    origin: &SaveOrigin,
    chosen: Option<PathBuf>,
    fork_id: &str,
    history: Option<String>,
) -> Result<Option<SaveReceipt>, String> {
    let Some(path) = chosen else { return Ok(None) };
    let store = FileStore::new(path.clone()).with_history(history);
    let saved = windows.save_selected((label, document_id), origin, &path, fork_id, |dag| {
        store.stage(dag)
    })?;
    Ok(Some(SaveReceipt {
        document: DocumentData::from(&saved.live),
        saved_document: saved.disk.as_ref().map(DocumentData::from),
        revision: saved.revision,
        path: path.to_string_lossy().into_owned(),
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveReceipt {
    document: DocumentData,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_document: Option<DocumentData>,
    revision: u64,
    path: String,
}

#[derive(Serialize)]
pub struct LiveSnapshot {
    document: DocumentData,
    revision: u64,
    path: Option<String>,
}

/// The webview asks on load, in case an agent set a DAG before the window was listening.
#[tauri::command]
pub fn live_dag(
    window: tauri::WebviewWindow,
    windows: tauri::State<Arc<DocumentWindows>>,
) -> Result<Option<LiveSnapshot>, String> {
    Ok(windows.get(window.label())?.read(|state| {
        state.initialized.then(|| LiveSnapshot {
            document: DocumentData::from(&state.dag),
            revision: state.revision,
            path: state.path.clone(),
        })
    }))
}

/// The webview reports every edit so agents reading over MCP see what the user sees.
#[tauri::command]
pub fn sync_dag(
    window: tauri::WebviewWindow,
    windows: tauri::State<Arc<DocumentWindows>>,
    document: DocumentData,
    prompts: Prompts,
    path: Option<String>,
    revision: u64,
) -> Result<(), String> {
    windows.with_target(Some(window.label()), None, |_, live| {
        live.sync(Dag::from(document), prompts, path, revision)
    })
}

#[tauri::command]
pub fn switch_dag(
    window: tauri::WebviewWindow,
    windows: tauri::State<Arc<DocumentWindows>>,
    previous_document_id: String,
    document: DocumentData,
    prompts: Prompts,
    path: Option<String>,
    revision: u64,
) -> Result<u64, String> {
    windows.with_target(Some(window.label()), None, |_, live| {
        live.switch_document(
            &previous_document_id,
            Dag::from(document),
            prompts,
            path,
            revision,
        )
    })
}

#[tauri::command]
pub fn get_run_state(
    window: tauri::WebviewWindow,
    windows: tauri::State<Arc<DocumentWindows>>,
) -> Result<RunState, String> {
    Ok(windows.get(window.label())?.read(|state| state.run.clone()))
}

#[tauri::command]
pub fn set_run_mode(
    window: tauri::WebviewWindow,
    windows: tauri::State<Arc<DocumentWindows>>,
    active: bool,
) -> Result<RunState, String> {
    Ok(windows.get(window.label())?.set_run_mode(active))
}

#[derive(Serialize)]
pub struct TemplateData {
    name: String,
    document: DocumentData,
}

/// The templates shipped with the app, then the ones in the `templates` folder of the app's config directory.
#[tauri::command]
pub fn templates(app: AppHandle) -> Vec<TemplateData> {
    let own = app
        .path()
        .app_config_dir()
        .map(|folder| templates::from_folder(&folder.join("templates")))
        .unwrap_or_default();
    templates::built_in()
        .into_iter()
        .chain(own)
        .map(|template| TemplateData {
            name: template.name,
            document: DocumentData::from(&template.document),
        })
        .collect()
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use crate::{
        application::{DagNotifier, DocumentStore},
        domain::{AgentKind, Workspace},
    };
    struct Quiet;
    impl DagNotifier for Quiet {
        fn replaced(&self, _: &Dag, _: u64) {}
        fn run_changed(&self, _: &RunState) {}
    }

    #[test]
    fn a_share_copy_leaves_out_this_computer_and_never_replaces_the_open_file() {
        let folder = tempfile::tempdir().unwrap();
        let copy = folder.path().join("copy.fluffydag");
        let mut dag = Dag::empty();
        dag.title = Some("Plan".into());
        dag.ensure_document_id();
        dag.workspace = Some(Workspace {
            directory: Some("/Users/someone/secret".into()),
            agent: Some(AgentKind::Pi),
            session_id: Some("session".into()),
        });
        write_share_copy(copy.clone(), None, dag.clone()).unwrap();
        let shared = FileStore::new(copy.clone()).read().unwrap();
        assert_eq!(shared.title, dag.title);
        assert!(shared.workspace.is_none() && shared.document_id != dag.document_id);
        let text = std::fs::read_to_string(&copy).unwrap();
        assert!(!text.contains("fluffy-history"));
        assert!(write_share_copy(copy.clone(), Some(&copy), dag).is_err());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), text);
    }

    #[test]
    fn a_picker_cancels_or_commits_to_the_same_live_document() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("original.yaml");
        let copy = temp.path().join("copy.json");
        let windows = DocumentWindows::default();
        let window = windows.register(|_| Box::new(Quiet));
        let live = windows.get(&window).unwrap();
        let mut graph = Dag::empty();
        graph.ensure_document_id();
        graph.workspace = Some(Workspace {
            directory: Some(temp.path().to_string_lossy().into_owned()),
            agent: Some(AgentKind::Pi),
            session_id: Some("original-session".into()),
        });
        let id = graph.document_id.clone().unwrap();
        let fork = uuid::Uuid::new_v4().to_string();
        live.sync(graph.clone(), Default::default(), None, 0)
            .unwrap();
        let pick = |origin: &SaveOrigin, path| {
            finish_save(&windows, &window, &id, origin, path, &fork, None)
        };
        let first = live.save_origin();
        assert!(pick(&first, None).unwrap().is_none());
        assert_eq!(
            live.read(|s| (s.dag.clone(), s.revision, s.path.clone())),
            (graph.clone(), 0, None)
        );
        pick(&first, Some(source.clone())).unwrap();
        assert_eq!(FileStore::new(source.clone()).read().unwrap(), graph);
        let prior = live.save_origin();
        assert!(pick(&prior, Some(temp.path().join("missing/dir/copy.yaml"))).is_err());
        assert_eq!(live.read(|s| s.revision), 1);
        live.edit_at(None, false, |current| {
            let mut modified = current.clone();
            modified.serial = Some(17);
            Ok(modified)
        })
        .unwrap();
        pick(&prior, Some(source.clone())).unwrap();
        let original = FileStore::new(source.clone()).read().unwrap();
        assert_eq!(original.document_id.as_deref(), Some(id.as_str()));
        assert_eq!(original.serial, Some(17));
        assert_eq!(original.workspace, graph.workspace);

        let pick_copy = live.save_origin();
        let revision = live.read(|s| s.revision);
        live.switch_document(
            &id,
            original.clone(),
            Default::default(),
            Some(source.to_string_lossy().into()),
            revision,
        )
        .unwrap();
        assert!(pick(&pick_copy, Some(copy.clone())).is_err());
        assert!(!copy.exists());
        let pick_copy = live.save_origin();
        // Agent edits while the dialog is up go into the saved copy.
        live.edit_at(None, false, |dag| {
            let mut next = dag.clone();
            next.serial = Some(19);
            Ok(next)
        })
        .unwrap();
        let before = live.read(|s| s.revision);
        let receipt = pick(&pick_copy, Some(copy.clone())).unwrap().unwrap();
        let saved_copy = FileStore::new(copy.clone()).read().unwrap();
        assert_eq!(saved_copy.document_id.as_deref(), Some(fork.as_str()));
        assert_eq!(saved_copy.serial, Some(19));
        let ws = saved_copy.workspace.as_ref().unwrap();
        assert_eq!(ws.agent, Some(AgentKind::Pi));
        assert!(ws.session_id.is_none());
        assert_eq!(ws.directory, original.workspace.as_ref().unwrap().directory);
        assert_eq!(live.read(|s| s.dag.clone()), saved_copy);
        assert_eq!(Dag::from(receipt.document), saved_copy);
        assert_eq!(FileStore::new(source).read().unwrap(), original);
        assert!(live
            .sync(original, Default::default(), None, before)
            .is_err());
        assert!(live.read(|s| s.dag.workspace.as_ref().unwrap().session_id.is_none()));
    }
}
