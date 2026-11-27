use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RepoKind {
    #[default]
    Git,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub id: String,
    pub path: PathBuf,
    pub display_name: String,
    #[serde(default)]
    pub kind: RepoKind,
    #[serde(default)]
    pub worktree_base_ref: Option<String>,
    #[serde(default)]
    pub added_at: u64,
}

/// User-owned metadata for a workspace, keyed by workspace id. Git-derived fields are not stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceMeta {
    pub display_name: Option<String>,
    pub comment: String,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub created_with_agent: Option<String>,
    pub base_ref: Option<String>,
    pub last_activity_at: u64,
}

/// A place an agent works: a git worktree of a repo, or a plain folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    /// `${repo_id}::${path}`, matching the Electron app's worktree id.
    pub id: String,
    pub repo_id: String,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub is_main: bool,
    pub kind: RepoKind,
}

impl Workspace {
    /// On Windows, git reports `C:/x` while joined paths are `C:\x`; normalize so both map to one id.
    pub fn make_id(repo_id: &str, path: &std::path::Path) -> String {
        let path = path.display().to_string();
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        format!("{repo_id}::{path}")
    }

    pub fn label(&self, meta: Option<&WorkspaceMeta>) -> String {
        if let Some(name) = meta.and_then(|m| m.display_name.clone()).filter(|n| !n.is_empty()) {
            return name;
        }
        if let Some(branch) = &self.branch {
            return branch.rsplit('/').next().unwrap_or(branch).to_string();
        }
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.display().to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiState {
    pub active_workspace_id: Option<String>,
    pub sidebar_width: f32,
    pub right_panel_open: bool,
    pub collapsed_repo_ids: Vec<String>,
}

impl Default for UiState {
    fn default() -> Self {
        Self { active_workspace_id: None, sidebar_width: 260.0, right_panel_open: true, collapsed_repo_ids: Vec::new() }
    }
}

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistedState {
    pub schema_version: u32,
    pub repos: Vec<Repo>,
    pub workspace_meta: HashMap<String, WorkspaceMeta>,
    pub settings: Settings,
    pub ui: UiState,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            repos: Vec::new(),
            workspace_meta: HashMap::new(),
            settings: Settings::default(),
            ui: UiState::default(),
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
