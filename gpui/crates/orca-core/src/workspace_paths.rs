use std::path::{Path, PathBuf};

use crate::settings::{BranchPrefix, Settings};

/// Turns free text into a name safe for both a directory and a git branch component.
pub fn sanitize_name(input: &str) -> String {
    let mut out = String::new();
    for c in input.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches(|c| c == '-' || c == '.').replace("..", ".");
    if out.is_empty() { "workspace".into() } else { out }
}

/// Matches `computeWorktreePath`: `<workspaceDir>/<repoName>/<name>` when nesting, else `<workspaceDir>/<name>`.
pub fn compute_worktree_path(settings: &Settings, repo_path: &Path, name: &str) -> PathBuf {
    let name = sanitize_name(name);
    let repo_name = crate::store::dir_name(repo_path);
    if settings.nest_workspaces {
        settings.workspace_dir.join(repo_name).join(name)
    } else {
        settings.workspace_dir.join(name)
    }
}

/// Appends `-2`, `-3`, ... until neither the directory nor the branch is taken.
pub fn unique_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}-{n}")).find(|c| !taken(c)).unwrap()
}

pub fn branch_name(settings: &Settings, git_username: Option<&str>, name: &str) -> String {
    let name = sanitize_name(name);
    let prefix = match settings.branch_prefix {
        BranchPrefix::None => None,
        BranchPrefix::Custom => Some(settings.branch_prefix_custom.trim().to_string()),
        BranchPrefix::GitUsername => git_username.map(sanitize_name),
    };
    match prefix.filter(|p| !p.is_empty()) {
        Some(p) => format!("{}/{name}", p.trim_end_matches('/')),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_to_safe_path_and_ref_component() {
        assert_eq!(sanitize_name("  Fix Login Bug!! "), "fix-login-bug");
        assert_eq!(sanitize_name("../../etc/passwd"), "etc-passwd");
        assert_eq!(sanitize_name("..."), "workspace");
        assert!(!sanitize_name("a/../b").contains('/'));
    }
}
