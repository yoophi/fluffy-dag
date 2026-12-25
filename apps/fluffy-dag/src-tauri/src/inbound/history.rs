//! Earlier versions of each document, with who made the change: the user or an agent over MCP.
//!
//! A version is one file in the document's folder, named `<started>-<at>-<by>.json` so that listing
//! never reads the documents. The same author's changes within `SESSION` share one version.
//!
//! shortcut: an untitled document that is closed without unsaved work, or lost in a crash, leaves its
//! folder behind; clean those up when the History folder grows.
//!
//! shortcut: a copy per app, like `drafts.rs`; both move to a shared package together.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, State};

const SESSION: u64 = 5 * 60 * 1000;
/// The oldest versions go first once a document has more than this.
const MAX_VERSIONS: usize = 200;
const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    Me,
    Agent,
    /// The document as it was opened, when that is not the last known version.
    File,
}

#[derive(Clone, Debug, Serialize)]
pub struct Version {
    name: String,
    #[serde(skip)]
    started: u64,
    at: u64,
    by: Author,
}

impl Version {
    fn new(started: u64, at: u64, by: Author) -> Self {
        let author = match by {
            Author::Me => "me",
            Author::Agent => "agent",
            Author::File => "file",
        };
        Self {
            name: format!("{started:013}-{at:013}-{author}.json"),
            started,
            at,
            by,
        }
    }

    fn parse(name: &str) -> Option<Self> {
        let mut parts = name.strip_suffix(".json")?.splitn(3, '-');
        let (started, at) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        let by = match parts.next()? {
            "me" => Author::Me,
            "agent" => Author::Agent,
            "file" => Author::File,
            _ => return None,
        };
        // a name that does not round-trip is not one of ours, so it can never leave the folder
        Some(Self::new(started, at, by)).filter(|version| version.name == name)
    }
}

pub struct History {
    dir: PathBuf,
    lock: Mutex<()>,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(text)?).map_err(text)
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing folder")?;
    fs::create_dir_all(dir).map_err(text)?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir).map_err(text)?;
    temporary
        .write_all(&serde_json::to_vec(value).map_err(text)?)
        .map_err(text)?;
    temporary.persist(path).map_err(text)?;
    Ok(())
}

impl History {
    pub fn new(app: &AppHandle) -> tauri::Result<Self> {
        Ok(Self::at(super::drafts::data_dir(app)?.join("History")))
    }

    fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::default(),
        }
    }

    fn folder(&self, id: &str) -> Result<PathBuf, String> {
        Ok(self
            .dir
            .join(uuid::Uuid::parse_str(id).map_err(text)?.to_string()))
    }

    /// Which history belongs to which file.
    fn paths(&self) -> Result<HashMap<String, String>, String> {
        let file = self.dir.join("paths.json");
        if file.exists() {
            read(&file)
        } else {
            Ok(HashMap::new())
        }
    }

    /// Oldest first.
    fn versions(&self, id: &str) -> Result<Vec<Version>, String> {
        let entries = match fs::read_dir(self.folder(id)?) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(text(error)),
        };
        let mut versions: Vec<Version> = entries
            .filter_map(|entry| Version::parse(entry.ok()?.file_name().to_str()?))
            .collect();
        versions.sort_by_key(|version| (version.started, version.at));
        Ok(versions)
    }

    fn record(
        &self,
        id: &str,
        by: Author,
        apart: bool,
        document: &Value,
        now: u64,
    ) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        let folder = self.folder(id)?;
        let mut versions = self.versions(id)?;
        let last = versions.last().cloned();
        if let (Author::File, Some(last)) = (by, &last) {
            if read::<Value>(&folder.join(&last.name)).is_ok_and(|known| known == *document) {
                return Ok(());
            }
        }
        let continued = last.clone().filter(|last| {
            !apart
                && by != Author::File
                && last.by == by
                && now.saturating_sub(last.started) < SESSION
        });
        let version = match &continued {
            Some(last) => Version::new(last.started, now, by),
            None => Version::new(last.map_or(now, |last| now.max(last.started + 1)), now, by),
        };
        write(&folder.join(&version.name), document)?;
        if let Some(old) = continued.filter(|old| old.name != version.name) {
            fs::remove_file(folder.join(&old.name)).map_err(text)?;
            versions.pop();
        }
        // the new version itself always stays
        let size = |name: &str| fs::metadata(folder.join(name)).map_or(0, |file| file.len());
        let mut bytes =
            size(&version.name) + versions.iter().map(|old| size(&old.name)).sum::<u64>();
        let mut count = versions.len() + 1;
        for old in &versions {
            if count <= MAX_VERSIONS && bytes <= MAX_BYTES {
                break;
            }
            bytes -= size(&old.name);
            count -= 1;
            fs::remove_file(folder.join(&old.name)).map_err(text)?;
        }
        Ok(())
    }

    /// The history of the file at `path`, started now if it has none.
    fn open(&self, path: &str) -> Result<String, String> {
        let _guard = self.lock.lock().unwrap();
        let mut paths = self.paths()?;
        if let Some(id) = paths.get(path) {
            return Ok(id.clone());
        }
        let id = uuid::Uuid::new_v4().to_string();
        paths.insert(path.to_owned(), id.clone());
        write(&self.dir.join("paths.json"), &paths)?;
        Ok(id)
    }

    /// The document with history `id` was saved or moved to `path`. Returns the history it goes on with:
    /// a second file gets its own copy, and a file that was overwritten keeps its earlier versions.
    fn bind(&self, id: &str, path: &str) -> Result<String, String> {
        let _guard = self.lock.lock().unwrap();
        let mut paths = self.paths()?;
        if paths.get(path).is_some_and(|known| known == id) {
            return Ok(id.to_owned());
        }
        paths.retain(|other, known| known != id || Path::new(other).exists());
        let shared = paths.values().any(|known| known == id);
        let target = match paths.get(path) {
            Some(known) => known.clone(),
            None if shared => uuid::Uuid::new_v4().to_string(),
            None => id.to_owned(),
        };
        if target != id {
            let (from, to) = (self.folder(id)?, self.folder(&target)?);
            fs::create_dir_all(&to).map_err(text)?;
            for version in self.versions(id)? {
                fs::copy(from.join(&version.name), to.join(&version.name)).map_err(text)?;
            }
            if !shared {
                let _ = fs::remove_dir_all(from);
            }
        }
        paths.insert(path.to_owned(), target.clone());
        write(&self.dir.join("paths.json"), &paths)?;
        Ok(target)
    }

    /// Deletes the history of a document the user discarded before it had a file.
    pub fn forget(&self, id: &str) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        if self.paths()?.values().any(|known| known == id) {
            return Ok(());
        }
        match fs::remove_dir_all(self.folder(id)?) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(text(error)),
            _ => Ok(()),
        }
    }
}

#[tauri::command(async)]
pub fn open_history(history: State<History>, path: String) -> Result<String, String> {
    history.open(&path)
}

#[tauri::command(async)]
pub fn bind_history(history: State<History>, id: String, path: String) -> Result<String, String> {
    history.bind(&id, &path)
}

/// `apart` starts a new version even right after a change by the same author.
#[tauri::command(async)]
pub fn record_history(
    history: State<History>,
    id: String,
    by: Author,
    apart: bool,
    document: Value,
) -> Result<(), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(text)?
        .as_millis() as u64;
    history.record(&id, by, apart, &document, now)
}

/// Newest first.
#[tauri::command(async)]
pub fn list_history(history: State<History>, id: String) -> Result<Vec<Version>, String> {
    let _guard = history.lock.lock().unwrap();
    let mut versions = history.versions(&id)?;
    versions.reverse();
    Ok(versions)
}

#[tauri::command(async)]
pub fn read_history(history: State<History>, id: String, name: String) -> Result<Value, String> {
    let version = Version::parse(&name).ok_or("Unknown version")?;
    read(&history.folder(&id)?.join(version.name))
}

#[tauri::command(async)]
pub fn forget_history(history: State<History>, id: String) -> Result<(), String> {
    history.forget(&id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn history() -> (tempfile::TempDir, History, String) {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("History"));
        (dir, history, uuid::Uuid::new_v4().to_string())
    }

    fn authors(history: &History, id: &str) -> Vec<Author> {
        let versions = history.versions(id).unwrap();
        versions.iter().map(|version| version.by).collect()
    }

    #[test]
    fn an_agents_change_is_its_own_version_between_the_users() {
        use Author::*;
        let (_dir, history, id) = history();
        let now = 1_000_000;
        history.record(&id, File, false, &json!(0), now).unwrap();
        history.record(&id, Agent, false, &json!(1), now).unwrap();
        history
            .record(&id, Agent, false, &json!(2), now + 10)
            .unwrap();
        history.record(&id, Me, false, &json!(3), now + 20).unwrap();
        history
            .record(&id, Me, false, &json!(4), now + SESSION)
            .unwrap();
        history
            .record(&id, Me, false, &json!(5), now + 20 + SESSION)
            .unwrap();
        assert_eq!(authors(&history, &id), [File, Agent, Me, Me]);
        let folder = history.folder(&id).unwrap();
        let documents: Vec<Value> = history
            .versions(&id)
            .unwrap()
            .iter()
            .map(|version| read(&folder.join(&version.name)).unwrap())
            .collect();
        assert_eq!(documents, [json!(0), json!(2), json!(4), json!(5)]);
        // restoring a version keeps what it replaces
        history
            .record(&id, Me, true, &json!(5), now + 30 + SESSION)
            .unwrap();
        assert_eq!(authors(&history, &id), [File, Agent, Me, Me, Me]);
        // opening the document as it was left adds nothing, a change made elsewhere does
        history
            .record(&id, File, false, &json!(5), now + 2 * SESSION)
            .unwrap();
        assert_eq!(authors(&history, &id).len(), 5);
        history
            .record(&id, File, false, &json!(6), now + 2 * SESSION)
            .unwrap();
        assert_eq!(authors(&history, &id).last(), Some(&File));
    }

    #[test]
    fn the_oldest_versions_make_room_for_new_ones() {
        let (_dir, history, id) = history();
        for step in 0..MAX_VERSIONS as u64 + 5 {
            history
                .record(&id, Author::Me, false, &json!(step), step * SESSION)
                .unwrap();
        }
        let versions = history.versions(&id).unwrap();
        assert_eq!(
            (versions.len(), versions[0].started),
            (MAX_VERSIONS, 5 * SESSION)
        );
    }

    #[test]
    fn a_history_follows_its_file_and_is_copied_for_a_second_one() {
        let (dir, history, id) = history();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        history
            .record(&id, Author::Me, false, &json!(1), 1)
            .unwrap();
        fs::write(path("a"), "").unwrap();
        assert_eq!(history.bind(&id, &path("a")).unwrap(), id);
        assert_eq!(history.open(&path("a")).unwrap(), id);

        fs::write(path("b"), "").unwrap();
        let copy = history.bind(&id, &path("b")).unwrap();
        assert_ne!(copy, id);
        assert_eq!(history.versions(&copy).unwrap().len(), 1);
        assert_eq!(history.versions(&id).unwrap().len(), 1);

        fs::rename(path("a"), path("c")).unwrap();
        assert_eq!(history.bind(&id, &path("c")).unwrap(), id);

        // saving an untitled document over a file adds to that file's history
        let untitled = uuid::Uuid::new_v4().to_string();
        history
            .record(&untitled, Author::Me, false, &json!(2), 2)
            .unwrap();
        assert_eq!(history.bind(&untitled, &path("c")).unwrap(), id);
        assert_eq!(history.versions(&id).unwrap().len(), 2);

        history.forget(&id).unwrap();
        assert_eq!(
            history.versions(&id).unwrap().len(),
            2,
            "a file's history stays"
        );
    }

    #[test]
    fn only_version_names_are_read() {
        assert!(Version::parse("../../secret.json").is_none());
        assert!(Version::parse("1-1-me.json").is_none());
        let name = Version::new(1, 2, Author::Agent).name;
        assert_eq!(Version::parse(&name).unwrap().name, name);
    }
}
