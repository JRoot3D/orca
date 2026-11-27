use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{PersistedState, Repo, RepoKind, now_ms};

pub const STATE_FILE: &str = "orca-native-data.json";

/// `ORCA_NATIVE_USER_DATA` overrides the directory (tests, isolated profiles).
pub fn user_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ORCA_NATIVE_USER_DATA") {
        return PathBuf::from(dir);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("orca-native")
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(STATE_FILE) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Missing file yields defaults; a corrupt file is moved aside instead of silently overwritten.
    pub fn load(&self) -> PersistedState {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return PersistedState::default();
        };
        match serde_json::from_str(&raw) {
            Ok(state) => state,
            Err(err) => {
                eprintln!("orca: unreadable state at {}: {err}", self.path.display());
                let _ = fs::rename(&self.path, self.path.with_extension(format!("corrupt-{}.json", now_ms())));
                PersistedState::default()
            }
        }
    }

    /// Writes to a temp file then renames so a crash never leaves a truncated state file.
    pub fn save(&self, state: &PersistedState) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(state)?)?;
        fs::rename(&tmp, &self.path).with_context(|| format!("replace {}", self.path.display()))
    }
}

/// Reads repos from the Electron app's `orca-data.json`, if one exists.
pub fn import_electron_repos() -> Vec<Repo> {
    let Some(config) = dirs::config_dir() else { return Vec::new() };
    for name in ["orca", "Orca"] {
        let path = config.join(name).join("orca-data.json");
        if let Ok(raw) = fs::read_to_string(&path) {
            return parse_electron_repos(&raw);
        }
    }
    Vec::new()
}

pub fn parse_electron_repos(raw: &str) -> Vec<Repo> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else { return Vec::new() };
    let Some(repos) = value.get("repos").and_then(|r| r.as_array()) else { return Vec::new() };
    repos
        .iter()
        .filter(|r| r.get("connectionId").map_or(true, |c| c.is_null()))
        .filter_map(|r| {
            let path = PathBuf::from(r.get("path")?.as_str()?);
            Some(Repo {
                id: r.get("id")?.as_str()?.to_string(),
                display_name: r
                    .get("displayName")
                    .and_then(|d| d.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| dir_name(&path)),
                kind: if r.get("kind").and_then(|k| k.as_str()) == Some("folder") { RepoKind::Folder } else { RepoKind::Git },
                worktree_base_ref: r.get("worktreeBaseRef").and_then(|b| b.as_str()).map(str::to_string),
                added_at: r.get("addedAt").and_then(|a| a.as_u64()).unwrap_or(0),
                path,
            })
        })
        .collect()
}

pub fn dir_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_quarantines_corrupt_state() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut state = PersistedState::default();
        state.repos.push(Repo {
            id: "r1".into(),
            path: "/x/y".into(),
            display_name: "y".into(),
            kind: RepoKind::Folder,
            worktree_base_ref: None,
            added_at: 7,
        });
        state.workspace_meta.entry("r1::/x/y".into()).or_default().is_pinned = true;
        store.save(&state).unwrap();
        assert_eq!(store.load(), state);

        fs::write(store.path(), "{ not json").unwrap();
        assert_eq!(store.load(), PersistedState::default());
        assert!(!store.path().exists(), "corrupt file must be moved aside, not overwritten");
    }

    #[test]
    fn imports_local_electron_repos_only() {
        let raw = r#"{"repos":[
            {"id":"a","path":"/src/a","displayName":"A","addedAt":1},
            {"id":"b","path":"/src/b","displayName":"B","kind":"folder","connectionId":null},
            {"id":"c","path":"/remote/c","displayName":"C","connectionId":"ssh-1"}]}"#;
        let repos = parse_electron_repos(raw);
        assert_eq!(repos.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(repos[1].kind, RepoKind::Folder);
    }
}
