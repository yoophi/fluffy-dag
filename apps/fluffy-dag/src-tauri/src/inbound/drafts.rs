//! Unsaved work stays on disk until it is saved or explicitly discarded.
//!
//! shortcut: fluffy-canvas, fluffy-dag and fluffy-mind each hold a copy of this file and of the
//! webview's `drafts` folder; move both to a shared package when a change has to land in all three.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, EventTarget, Listener, Manager, State, WebviewWindow,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftInfo {
    id: String,
    title: String,
    /// The file this work belongs to, if it was ever saved.
    path: Option<String>,
    kept_at: u64,
    /// When that file was last written as this draft began, to notice a later change by someone else.
    file_time: Option<u64>,
    /// The document's edit history.
    history: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Draft {
    #[serde(flatten)]
    info: DraftInfo,
    document: Value,
}

/// The draft an open window is writing to.
#[derive(Clone)]
struct Live {
    id: String,
    path: Option<String>,
    file_time: Option<u64>,
}

pub struct Drafts {
    dir: PathBuf,
    live: Mutex<HashMap<String, Live>>,
    offered: AtomicBool,
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn file_time(path: &str) -> Option<u64> {
    fs::metadata(path).ok()?.modified().ok().map(millis)
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Where drafts and history live. A development build keeps its own; FLUFFY_DATA_DIR moves it for tests.
pub fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    match std::env::var_os("FLUFFY_DATA_DIR") {
        Some(dir) => Ok(dir.into()),
        None if cfg!(dev) => Ok(app.path().app_data_dir()?.join("dev")),
        None => app.path().app_data_dir(),
    }
}

impl Drafts {
    pub fn new(app: &AppHandle) -> tauri::Result<Self> {
        Ok(Self::at(data_dir(app)?.join("Drafts")))
    }

    fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            live: Mutex::default(),
            offered: AtomicBool::new(false),
        }
    }

    fn file(&self, id: &str) -> Result<PathBuf, String> {
        let id = uuid::Uuid::parse_str(id).map_err(text)?;
        Ok(self.dir.join(format!("{id}.json")))
    }

    fn keep(
        &self,
        window: &str,
        title: String,
        path: Option<String>,
        history: Option<String>,
        document: Value,
    ) -> Result<(), String> {
        let mut live = self.live.lock().unwrap();
        let entry = match live.get(window) {
            Some(entry) if entry.path == path => entry.clone(),
            other => Live {
                id: other.map_or_else(
                    || uuid::Uuid::new_v4().to_string(),
                    |entry| entry.id.clone(),
                ),
                file_time: path.as_deref().and_then(file_time),
                path: path.clone(),
            },
        };
        let draft = Draft {
            info: DraftInfo {
                id: entry.id.clone(),
                title,
                path,
                kept_at: millis(SystemTime::now()),
                file_time: entry.file_time,
                history,
            },
            document,
        };
        fs::create_dir_all(&self.dir).map_err(text)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.dir).map_err(text)?;
        temporary
            .write_all(&serde_json::to_vec(&draft).map_err(text)?)
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(text)?;
        temporary.persist(self.file(&entry.id)?).map_err(text)?;
        live.insert(window.to_owned(), entry);
        Ok(())
    }

    /// Deletes the window's draft: its work was saved, or the user discarded it.
    fn drop_live(&self, window: &str) -> Result<(), String> {
        let mut live = self.live.lock().unwrap();
        if let Some(entry) = live.get(window) {
            delete(&self.file(&entry.id)?)?;
            live.remove(window);
        }
        Ok(())
    }

    /// Lets go of the window's draft and leaves it on disk for later.
    pub fn release(&self, window: &str) {
        self.live.lock().unwrap().remove(window);
    }

    /// Drafts no open window is writing to, newest first.
    fn list(&self) -> Result<Vec<DraftInfo>, String> {
        let live = self.live.lock().unwrap();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(text(error)),
        };
        let mut drafts: Vec<DraftInfo> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
            .filter_map(|path| match read(&path) {
                Ok(info) => Some(info),
                Err(error) => {
                    eprintln!("Could not read the draft {}: {error}", path.display());
                    None
                }
            })
            .filter(|draft: &DraftInfo| !live.values().any(|entry| entry.id == draft.id))
            .collect();
        drafts.sort_by_key(|draft| std::cmp::Reverse(draft.kept_at));
        Ok(drafts)
    }

    /// Hands a draft to a window, which goes on writing to it.
    pub fn claim(&self, window: &str, id: &str) -> Result<Draft, String> {
        let mut live = self.live.lock().unwrap();
        if live
            .iter()
            .any(|(other, entry)| other != window && entry.id == id)
        {
            return Err("다른 창에서 이미 연 임시본입니다.".into());
        }
        let mut draft: Draft = read(&self.file(id)?)?;
        // Saving over a file that changed since would lose that change, so the work comes back without its file.
        draft.info.path = draft
            .info
            .path
            .filter(|path| file_time(path) == draft.info.file_time);
        live.insert(
            window.to_owned(),
            Live {
                id: draft.info.id.clone(),
                path: draft.info.path.clone(),
                file_time: draft.info.file_time,
            },
        );
        Ok(draft)
    }

    fn discard(&self, id: &str) -> Result<DraftInfo, String> {
        let live = self.live.lock().unwrap();
        if live.values().any(|entry| entry.id == id) {
            return Err("열려 있는 임시본은 폐기할 수 없습니다.".into());
        }
        let file = self.file(id)?;
        let info = read(&file)?;
        delete(&file)?;
        Ok(info)
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(text)?).map_err(text)
}

fn delete(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(text(error)),
        _ => Ok(()),
    }
}

#[tauri::command(async)]
pub fn keep_draft(
    window: WebviewWindow,
    drafts: State<Drafts>,
    title: String,
    path: Option<String>,
    history: Option<String>,
    document: Value,
) -> Result<(), String> {
    drafts.keep(window.label(), title, path, history, document)
}

#[tauri::command(async)]
pub fn drop_draft(window: WebviewWindow, drafts: State<Drafts>) -> Result<(), String> {
    drafts.drop_live(window.label())
}

#[tauri::command(async)]
pub fn release_draft(window: WebviewWindow, drafts: State<Drafts>) {
    drafts.release(window.label());
}

/// The kept drafts. At startup only the first window to ask gets them, so one window offers them.
#[tauri::command(async)]
pub fn list_drafts(drafts: State<Drafts>, startup: bool) -> Result<Vec<DraftInfo>, String> {
    if startup && drafts.offered.swap(true, Ordering::Relaxed) {
        return Ok(Vec::new());
    }
    drafts.list()
}

#[tauri::command(async)]
pub fn claim_draft(
    window: WebviewWindow,
    drafts: State<Drafts>,
    id: String,
) -> Result<Draft, String> {
    drafts.claim(window.label(), &id)
}

/// The draft this window was opened for, or was writing to before a reload.
#[tauri::command(async)]
pub fn bound_draft(window: WebviewWindow, drafts: State<Drafts>) -> Result<Option<Draft>, String> {
    let id = drafts
        .live
        .lock()
        .unwrap()
        .get(window.label())
        .map(|entry| entry.id.clone());
    id.map(|id| drafts.claim(window.label(), &id)).transpose()
}

#[tauri::command(async)]
pub fn discard_draft(
    drafts: State<Drafts>,
    history: State<super::history::History>,
    id: String,
) -> Result<(), String> {
    match drafts.discard(&id)?.history {
        Some(id) => history.forget(&id),
        None => Ok(()),
    }
}

/// Adds the draft list to the File menu, and replaces Quit: the predefined one ends the process
/// without telling the windows. Call it on the untouched default menu, where Quit is the last item
/// of the first submenu.
pub fn extend_menu(app: &AppHandle, menu: &Menu<tauri::Wry>) -> tauri::Result<()> {
    let items = menu.items()?;
    if let Some(first) = items.first().and_then(|item| item.as_submenu()) {
        let last = first.items()?.len().saturating_sub(1);
        first.remove_at(last)?;
        let label = format!("{} 종료", app.package_info().name);
        first.append(&MenuItem::with_id(
            app,
            "quit-app",
            label,
            true,
            Some("CmdOrCtrl+Q"),
        )?)?;
    }
    for item in &items {
        if let Some(file) = item.as_submenu() {
            if file.text()? == "File" {
                file.insert(
                    &MenuItem::with_id(app, "show-drafts", "보관된 임시본…", true, None::<&str>)?,
                    0,
                )?;
            }
        }
    }
    Ok(())
}

/// Handles the items of `extend_menu`; false for any other item.
pub fn on_menu(app: &AppHandle, id: &str) -> bool {
    match id {
        "quit-app" => quit(app.clone()),
        "show-drafts" => {
            let windows = app.webview_windows();
            let window = windows
                .values()
                .find(|window| window.is_focused().unwrap_or(false))
                .or_else(|| windows.values().next());
            match window {
                Some(window) => {
                    let target = EventTarget::webview_window(window.label());
                    let _ = app.emit_to(target, "show-drafts", ());
                }
                // the next window to open offers them
                None => app
                    .state::<Drafts>()
                    .offered
                    .store(false, Ordering::Relaxed),
            }
        }
        _ => return false,
    }
    true
}

/// Quits once every window has kept its unsaved work, without asking about each document.
fn quit(app: AppHandle) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    std::thread::spawn(move || {
        let windows: Vec<_> = app
            .webview_windows()
            .into_keys()
            .map(|label| {
                let reply = format!("drafts-flushed-{}", uuid::Uuid::new_v4());
                let (send, receive) = mpsc::sync_channel(1);
                let listener = app.once(reply.clone(), move |event| {
                    let _ = send.send(event.payload() == "true");
                });
                let _ = app.emit_to(EventTarget::webview_window(&label), "flush-drafts", reply);
                (listener, receive)
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut kept = true;
        for (listener, receive) in windows {
            kept &= receive
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or(false);
            app.unlisten(listener);
        }
        if kept
            || app
                .dialog()
                .message("보관하지 못한 변경이 있습니다. 종료하면 그 내용이 사라질 수 있습니다.")
                .title("임시본을 보관하지 못했습니다")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "그래도 종료".into(),
                    "취소".into(),
                ))
                .blocking_show()
        {
            app.exit(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn drafts() -> (tempfile::TempDir, Drafts) {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::at(dir.path().join("Drafts"));
        (dir, drafts)
    }

    #[test]
    fn a_draft_outlives_its_window_until_it_is_saved_or_discarded() {
        let (_dir, drafts) = drafts();
        drafts
            .keep("a", "첫 제목".into(), None, None, json!({"n": 1}))
            .unwrap();
        drafts
            .keep("a", "제목".into(), None, None, json!({"n": 2}))
            .unwrap();
        assert!(
            drafts.list().unwrap().is_empty(),
            "an open window's draft is not offered"
        );

        drafts.release("a");
        let kept = drafts.list().unwrap();
        assert_eq!((kept.len(), kept[0].title.as_str()), (1, "제목"));

        let draft = drafts.claim("b", &kept[0].id).unwrap();
        assert_eq!(draft.document, json!({"n": 2}));
        assert!(drafts.claim("c", &kept[0].id).is_err());
        assert!(drafts.discard(&kept[0].id).is_err());

        drafts.drop_live("b").unwrap();
        assert!(drafts.list().unwrap().is_empty());
        drafts.drop_live("b").unwrap();
    }

    #[test]
    fn leaving_one_document_keeps_its_draft_apart_from_the_next() {
        let (_dir, drafts) = drafts();
        drafts
            .keep("a", "one".into(), None, None, json!(1))
            .unwrap();
        drafts.release("a");
        drafts
            .keep("a", "two".into(), None, None, json!(2))
            .unwrap();
        drafts.drop_live("a").unwrap();
        let kept = drafts.list().unwrap();
        assert_eq!((kept.len(), kept[0].title.as_str()), (1, "one"));
        drafts.discard(&kept[0].id).unwrap();
        assert!(drafts.list().unwrap().is_empty());
    }

    #[test]
    fn a_draft_loses_its_file_once_that_file_changed_elsewhere() {
        let (dir, drafts) = drafts();
        let file = dir.path().join("map.yaml");
        fs::write(&file, "one").unwrap();
        let path = Some(file.to_string_lossy().into_owned());
        drafts
            .keep("a", "t".into(), path.clone(), None, json!(1))
            .unwrap();
        drafts.release("a");
        let id = drafts.list().unwrap()[0].id.clone();
        assert_eq!(drafts.claim("a", &id).unwrap().info.path, path);
        drafts.release("a");

        let later = SystemTime::now() + Duration::from_secs(5);
        let handle = fs::File::options().write(true).open(&file).unwrap();
        handle.set_modified(later).unwrap();
        assert_eq!(drafts.claim("a", &id).unwrap().info.path, None);
    }

    #[test]
    fn an_unreadable_draft_stays_on_disk_and_does_not_hide_the_others() {
        let (_dir, drafts) = drafts();
        drafts
            .keep("a", "good".into(), None, None, json!(1))
            .unwrap();
        drafts.release("a");
        let broken = drafts.dir.join(format!("{}.json", uuid::Uuid::new_v4()));
        fs::write(&broken, "{").unwrap();
        assert_eq!(drafts.list().unwrap().len(), 1);
        assert!(broken.exists());
        assert!(drafts.claim("a", "../outside").is_err());
    }
}
