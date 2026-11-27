use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BranchPrefix {
    #[default]
    GitUsername,
    Custom,
    None,
}

/// Subset of the Electron app's `GlobalSettings` that the native app implements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub workspace_dir: PathBuf,
    pub nest_workspaces: bool,
    pub branch_prefix: BranchPrefix,
    pub branch_prefix_custom: String,
    pub default_tui_agent: Option<String>,
    pub terminal_font_family: String,
    pub terminal_font_size: f32,
    pub terminal_line_height: f32,
    /// Empty means `$SHELL` (unix) or `terminal_windows_shell` (windows).
    pub terminal_default_shell: String,
    pub terminal_windows_shell: String,
    pub skip_delete_worktree_confirm: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            workspace_dir: default_workspace_dir(),
            nest_workspaces: true,
            branch_prefix: BranchPrefix::GitUsername,
            branch_prefix_custom: String::new(),
            default_tui_agent: None,
            terminal_font_family: default_mono_font().into(),
            terminal_font_size: 14.0,
            terminal_line_height: 1.2,
            terminal_default_shell: String::new(),
            terminal_windows_shell: "powershell.exe".into(),
            skip_delete_worktree_confirm: false,
        }
    }
}

pub fn default_workspace_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("orca").join("workspaces")
}

fn default_mono_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(windows) {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

impl Settings {
    pub fn resolve_shell(&self) -> String {
        if !self.terminal_default_shell.trim().is_empty() {
            return self.terminal_default_shell.clone();
        }
        if cfg!(windows) {
            return self.terminal_windows_shell.clone();
        }
        std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
            if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() }
        })
    }
}
