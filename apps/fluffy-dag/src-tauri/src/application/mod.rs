mod run;
mod save;
pub use run::{RunReport, RunState};
pub use save::{same_destination, SaveOrigin};

use crate::domain::Dag;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

// Versions are shared across windows: reopening the same UUID in a fresh window must
// invalidate edits prepared against the old window, even when both files have one edit.
static DOCUMENT_VERSION: AtomicU64 = AtomicU64::new(1);

fn next_document_version() -> u64 {
    DOCUMENT_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// Publishing consumes the staged file. Dropping it leaves the destination unchanged.
pub type PublishFile = Box<dyn FnOnce() -> Result<(), String>>;
pub trait DocumentStore {
    fn read(&self) -> Result<Dag, String>;
    fn stage(&self, document: &Dag) -> Result<PublishFile, String>;
}

pub fn open_document(store: &impl DocumentStore) -> Result<Dag, String> {
    let document = store.read()?;
    document.validate()?;
    Ok(document)
}

pub fn save_document(store: &impl DocumentStore, document: &Dag) -> Result<(), String> {
    document.validate()?;
    store.stage(document)?()
}

// outbound port: tells the webview that an agent replaced the DAG
pub trait DagNotifier: Send + Sync {
    fn replaced(&self, document: &Dag, revision: u64);
    fn run_changed(&self, run: &RunState);
}

/// The execution prompt in each format the webview composes, keyed by the format's name.
pub type Prompts = std::collections::HashMap<String, String>;

/// The DAG on screen and the prompts composed from it, shared by the webview and coding agents.
pub struct LiveDag {
    state: Mutex<WindowDocument>,
    notifier: Box<dyn DagNotifier>,
}

pub struct WindowDocument {
    closed: bool,
    publishing_save: bool,
    pub dag: Dag,
    pub run: RunState,
    pub prompts: Prompts,
    pub path: Option<String>,
    /// Advances on agent edits, so delayed webview syncs cannot undo an edit made during startup.
    pub revision: u64,
    /// Version of the content, including edits synced by the webview.
    pub version: u64,
    pub initialized: bool,
    /// Fences file operations across saves and switches, including reopening the same UUID.
    location_epoch: u64,
}

impl LiveDag {
    fn new(notifier: Box<dyn DagNotifier>) -> Self {
        Self {
            state: Mutex::new(WindowDocument {
                closed: false,
                publishing_save: false,
                dag: Dag::empty(),
                run: RunState::default(),
                prompts: Prompts::new(),
                revision: 0,
                version: 0,
                initialized: false,
                location_epoch: 0,
                path: None,
            }),
            notifier,
        }
    }

    /// An agent replaces the DAG. The prompts stay empty until the webview recomposes them and syncs back.
    #[cfg(test)]
    pub fn replace(&self, document: Dag) -> Result<(), String> {
        self.edit_at(None, false, |_| Ok(document))
    }

    /// An agent changes part of the DAG: `change` gets the current one and returns the next, all under one lock.
    pub fn edit_at(
        &self,
        expected_version: Option<u64>,
        status_only: bool,
        change: impl FnOnce(&Dag) -> Result<Dag, String>,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if expected_version.is_some_and(|v| v != state.version) {
            return Err("문서가 변경되었습니다. get_dag로 다시 읽고 수정하세요.".into());
        }
        if state.run.active && !status_only {
            return Err(
                "Structure is locked in run mode. End the run before editing the DAG.".into(),
            );
        }
        let mut next = change(&state.dag)?;
        // The graph is editable over MCP. Root identity and agent settings belong to this document.
        next.document_id.clone_from(&state.dag.document_id);
        next.ensure_document_id();
        next.workspace.clone_from(&state.dag.workspace);
        next.validate()?;
        state.dag = next;
        state.version = next_document_version();
        state.prompts.clear();
        state.initialized = true;
        state.revision += 1;
        self.notifier.replaced(&state.dag, state.revision);
        Ok(())
    }

    /// The webview reports what the user sees now.
    pub fn sync(
        &self,
        document: Dag,
        prompts: Prompts,
        path: Option<String>,
        revision: u64,
    ) -> Result<(), String> {
        document.validate()?;
        let mut state = self.state.lock().unwrap();
        if revision != state.revision {
            return Err("문서가 갱신되었습니다. 최신 내용을 확인해 주세요.".into());
        }
        if state.publishing_save && path != state.path {
            return Err("파일을 저장하는 동안 경로가 바뀌었습니다.".into());
        }
        if state.initialized && state.dag.document_id != document.document_id {
            return Err("이 창에서 다른 문서가 열렸습니다.".into());
        }
        if state.run.active && !state.dag.permits_run_sync(&document) {
            state.revision += 1;
            self.notifier.replaced(&state.dag, state.revision);
            return Err("Structure is locked in run mode.".into());
        }
        if state.dag != document {
            state.version = next_document_version();
        }
        state.dag = document;
        state.prompts = prompts;
        state.path = path;
        state.initialized = true;
        Ok(())
    }

    pub fn switch_document(
        &self,
        previous_id: &str,
        document: Dag,
        prompts: Prompts,
        path: Option<String>,
        revision: u64,
    ) -> Result<u64, String> {
        document.validate()?;
        if document.document_id.is_none() {
            return Err("새 문서의 고유번호가 필요합니다.".into());
        }
        let mut state = self.state.lock().unwrap();
        if state.publishing_save {
            return Err("파일 저장을 마친 후 문서를 바꾸세요.".into());
        }
        if state.run.active
            || revision != state.revision
            || (state.initialized && state.dag.document_id.as_deref() != Some(previous_id))
        {
            return Err("문서가 바뀌었거나 실행 보기에서 잠겨 있습니다.".into());
        }
        state.location_epoch += 1;
        state.revision += 1;
        state.version = next_document_version();
        state.dag = document;
        state.prompts = prompts;
        state.path = path;
        state.initialized = true;
        Ok(state.revision)
    }

    pub fn set_run_mode(&self, active: bool) -> RunState {
        let mut state = self.state.lock().unwrap();
        if state.run.active != active {
            state.run = RunState {
                active,
                ..Default::default()
            };
            self.notifier.run_changed(&state.run);
        }
        state.run.clone()
    }

    pub fn report_run(&self, report: RunReport) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let WindowDocument { dag, run, .. } = &mut *state;
        run.report(dag, report)?;
        self.notifier.run_changed(run);
        Ok(())
    }

    pub fn read<T>(&self, view: impl FnOnce(&WindowDocument) -> T) -> T {
        view(&self.state.lock().unwrap())
    }
}

/// Window labels stay unique for the lifetime of the app, including after a window closes.
#[derive(Default)]
pub struct DocumentWindows {
    entries: Mutex<WindowEntries>,
}

#[derive(Default)]
struct WindowEntries {
    last: u64,
    documents: BTreeMap<String, Arc<LiveDag>>,
}

impl DocumentWindows {
    pub fn register(&self, notifier: impl FnOnce(&str) -> Box<dyn DagNotifier>) -> String {
        let mut entries = self.entries.lock().unwrap();
        entries.last += 1;
        let id = format!("w-{}", entries.last);
        let document = Arc::new(LiveDag::new(notifier(&id)));
        entries.documents.insert(id.clone(), document);
        id
    }

    pub fn list(&self) -> Vec<(String, Arc<LiveDag>)> {
        self.entries
            .lock()
            .unwrap()
            .documents
            .iter()
            .map(|(id, document)| (id.clone(), document.clone()))
            .collect()
    }

    /// Hold the registry through lookup and application so a close, file switch, or duplicate
    /// window cannot retarget an operation between checking the UUID and touching the document.
    pub fn with_target<T>(
        &self,
        requested: Option<&str>,
        document_id: Option<&str>,
        apply: impl FnOnce(&str, &Arc<LiveDag>) -> Result<T, String>,
    ) -> Result<T, String> {
        let entries = self.entries.lock().unwrap();
        let docs = &entries.documents;
        if let Some(id) = requested {
            let live = docs
                .get(id)
                .ok_or_else(|| format!("Unknown window {id}. Use list_windows."))?;
            if let Some(expected) = document_id {
                if !live.read(|s| s.dag.document_id.as_deref() == Some(expected)) {
                    return Err(
                        "이 창의 문서 고유번호가 다릅니다. documentId로 다시 조회하세요.".into(),
                    );
                }
            }
            return apply(id, live);
        }
        if let Some(expected) = document_id {
            let mut matched = docs
                .iter()
                .filter(|(_, live)| live.read(|s| s.dag.document_id.as_deref() == Some(expected)));
            let (id, live) = matched
                .next()
                .ok_or("대상 문서가 열려 있지 않습니다. 원래 문서를 여세요.")?;
            if matched.next().is_some() {
                return Err("같은 고유번호의 문서가 여러 창에 열려 있습니다. list_windows에서 창을 확인하고 window와 documentId를 함께 지정하세요.".into());
            }
            return apply(id, live);
        }
        if docs.len() == 1 {
            let (id, live) = docs.first_key_value().unwrap();
            return apply(id, live);
        }
        let ids = docs.keys().cloned().collect::<Vec<_>>().join(", ");
        Err(format!("Specify a window or documentId. Open windows: [{ids}]. Use list_windows or open_window."))
    }

    pub fn resolve(&self, requested: Option<&str>) -> Result<Arc<LiveDag>, String> {
        self.with_target(requested, None, |_, live| Ok(live.clone()))
    }

    pub fn get(&self, id: &str) -> Result<Arc<LiveDag>, String> {
        self.resolve(Some(id))
    }

    pub fn remove(&self, id: &str) {
        if let Some(live) = self.entries.lock().unwrap().documents.remove(id) {
            live.state.lock().unwrap().closed = true;
        }
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    struct Silent;
    impl DagNotifier for Silent {
        fn replaced(&self, _: &Dag, _: u64) {}
        fn run_changed(&self, _: &RunState) {}
    }

    #[test]
    fn an_early_agent_write_survives_a_delayed_initial_sync() {
        let live = LiveDag::new(Box::new(Silent));
        live.replace(Dag::empty()).unwrap(); // explicitly empty, distinct from no document on startup
        let mut stale = Dag::empty();
        stale.serial = Some(42);
        assert!(live.sync(stale, Prompts::new(), None, 0).is_err());
        live.read(|state| {
            assert!(state.initialized);
            assert_eq!(state.revision, 1);
            assert_eq!(state.dag.serial, None);
        });
    }

    #[test]
    fn replacing_the_graph_preserves_the_workspace_and_a_switch_rejects_late_syncs() {
        use crate::domain::{AgentKind, Workspace};
        let live = LiveDag::new(Box::new(Silent));
        let mut first = Dag::empty();
        first.ensure_document_id();
        first.workspace = Some(Workspace {
            directory: Some("/project".into()),
            agent: Some(AgentKind::Pi),
            session_id: Some("session-1".into()),
        });
        live.sync(first.clone(), Prompts::new(), None, 0).unwrap();
        live.replace(Dag::empty()).unwrap();
        live.read(|state| {
            assert_eq!(state.dag.document_id, first.document_id);
            assert_eq!(state.dag.workspace, first.workspace);
        });
        let mut second = Dag::empty();
        second.ensure_document_id();
        let revision = live
            .switch_document(
                first.document_id.as_deref().unwrap(),
                second.clone(),
                Prompts::new(),
                None,
                1,
            )
            .unwrap();
        assert!(live.sync(first.clone(), Prompts::new(), None, 1).is_err());
        assert!(live.sync(first, Prompts::new(), None, revision).is_err());
        live.read(|state| assert_eq!(state.dag, second));
    }

    #[test]
    fn windows_keep_separate_documents_and_never_reuse_closed_ids() {
        let windows = DocumentWindows::default();
        let first = windows.register(|_| Box::new(Silent));
        let second = windows.register(|_| Box::new(Silent));
        let mut doc = Dag::empty();
        doc.serial = Some(5);
        windows
            .get(&second)
            .unwrap()
            .sync(doc, Prompts::new(), None, 0)
            .unwrap();
        assert_eq!(
            windows.get(&first).unwrap().read(|state| state.dag.serial),
            None
        );
        assert_eq!(
            windows.get(&second).unwrap().read(|state| state.dag.serial),
            Some(5)
        );
        windows.remove(&first);
        assert!(windows.get(&first).is_err());
        assert_eq!(windows.register(|_| Box::new(Silent)), "w-3");
    }
}
