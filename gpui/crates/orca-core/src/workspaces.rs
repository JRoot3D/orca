use anyhow::{Result, bail};
use std::path::Path;

use crate::git;
use crate::model::{Repo, RepoKind, Workspace, now_ms};
use crate::settings::Settings;
use crate::store::dir_name;
use crate::workspace_paths::{branch_name, compute_worktree_path, sanitize_name, unique_name};

pub fn repo_from_path(path: &Path) -> Result<Repo> {
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    let (path, kind) = if git::is_git_repo(path) {
        (git::repo_toplevel(path)?, RepoKind::Git)
    } else {
        (path.canonicalize()?, RepoKind::Folder)
    };
    Ok(Repo {
        id: uuid::Uuid::new_v4().to_string(),
        display_name: dir_name(&path),
        path,
        kind,
        worktree_base_ref: None,
        added_at: now_ms(),
    })
}

/// Git repos expand to all their worktrees (main first); folder repos are a single workspace.
pub fn list_workspaces(repo: &Repo) -> Vec<Workspace> {
    try_list_workspaces(repo).unwrap_or_else(|err| {
        eprintln!("orca: listing worktrees of {} failed: {err}", repo.path.display());
        Vec::new()
    })
}

pub fn try_list_workspaces(repo: &Repo) -> Result<Vec<Workspace>> {
    if repo.kind == RepoKind::Folder {
        return Ok(vec![Workspace {
            id: Workspace::make_id(&repo.id, &repo.path),
            repo_id: repo.id.clone(),
            path: repo.path.clone(),
            branch: None,
            is_main: true,
            kind: RepoKind::Folder,
        }]);
    }
    Ok(git::list_worktrees(&repo.path)?
            .into_iter()
            .filter(|e| !e.is_bare)
            .map(|e| Workspace {
                id: Workspace::make_id(&repo.id, &e.path),
                repo_id: repo.id.clone(),
                path: e.path,
                branch: e.branch,
                is_main: e.is_main,
                kind: RepoKind::Git,
            })
            .collect())
}

pub struct CreatedWorkspace {
    pub workspace: Workspace,
    pub base_ref: String,
}

pub fn create_worktree(settings: &Settings, repo: &Repo, name: &str, base_ref: Option<&str>) -> Result<CreatedWorkspace> {
    if repo.kind != RepoKind::Git {
        bail!("{} is a folder, not a git repository", repo.display_name);
    }
    let username = git::run_git(&repo.path, &["config", "user.name"]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let base = sanitize_name(name);
    let unique = unique_name(&base, |candidate| {
        let branch = branch_name(settings, username.as_deref(), candidate);
        compute_worktree_path(settings, &repo.path, candidate).exists()
            || git::run_git(&repo.path, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok()
    });
    let path = compute_worktree_path(settings, &repo.path, &unique);
    let branch = branch_name(settings, username.as_deref(), &unique);
    let base_ref = base_ref
        .map(str::to_string)
        .or_else(|| repo.worktree_base_ref.clone())
        .unwrap_or_else(|| git::default_base_ref(&repo.path));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    git::add_worktree(&repo.path, &path, &branch, &base_ref)?;
    Ok(CreatedWorkspace {
        workspace: Workspace {
            id: Workspace::make_id(&repo.id, &path),
            repo_id: repo.id.clone(),
            path,
            branch: Some(branch),
            is_main: false,
            kind: RepoKind::Git,
        },
        base_ref,
    })
}

pub fn delete_worktree(repo: &Repo, workspace: &Workspace, force: bool) -> Result<()> {
    if workspace.is_main || workspace.kind != RepoKind::Git {
        bail!("the main worktree cannot be deleted");
    }
    git::remove_worktree(&repo.path, &workspace.path, force)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        assert!(Command::new("git").args(args).current_dir(dir).status().unwrap().success());
    }

    #[test]
    fn creates_lists_and_deletes_worktrees_against_real_git() {
        let root = tempfile::tempdir().unwrap();
        let repo_dir = root.path().join("my-repo");
        std::fs::create_dir(&repo_dir).unwrap();
        git(&repo_dir, &["init", "-q", "-b", "main"]);
        git(&repo_dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]);

        let repo = repo_from_path(&repo_dir).unwrap();
        let settings = Settings {
            workspace_dir: root.path().join("ws"),
            branch_prefix: crate::settings::BranchPrefix::None,
            ..Settings::default()
        };
        let first = create_worktree(&settings, &repo, "Fix Bug", None).unwrap();
        let second = create_worktree(&settings, &repo, "Fix Bug", None).unwrap();
        assert_eq!(first.base_ref, "main");
        assert_eq!(first.workspace.branch.as_deref(), Some("fix-bug"));
        assert_eq!(second.workspace.branch.as_deref(), Some("fix-bug-2"));
        assert_eq!(first.workspace.path, root.path().join("ws/my-repo/fix-bug"));

        let listed = list_workspaces(&repo);
        assert_eq!(listed.len(), 3);
        assert!(listed[0].is_main);
        assert!(delete_worktree(&repo, &listed[0], false).is_err());

        delete_worktree(&repo, &first.workspace, false).unwrap();
        assert_eq!(list_workspaces(&repo).len(), 2);
    }
}
