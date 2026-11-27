use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A `git` command that never opens a console window on Windows (the app is a GUI process).
fn git_command() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn run_git(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = git_command()
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .with_context(|| format!("failed to spawn git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn is_git_repo(path: &Path) -> bool {
    run_git(path, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false)
}

pub fn repo_toplevel(path: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(run_git(path, &["rev-parse", "--show-toplevel"])?.trim()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeEntry {
    pub path: PathBuf,
    pub head: Option<String>,
    /// Short branch name, `None` when detached.
    pub branch: Option<String>,
    pub is_bare: bool,
    pub is_main: bool,
}

/// Parses `git worktree list --porcelain`. The first entry is always the main worktree.
pub fn parse_worktree_list(porcelain: &str) -> Vec<GitWorktreeEntry> {
    let mut entries = Vec::new();
    for block in porcelain.split("\n\n") {
        let mut entry: Option<GitWorktreeEntry> = None;
        for line in block.lines() {
            if let Some(path) = line.strip_prefix("worktree ") {
                entry = Some(GitWorktreeEntry {
                    path: PathBuf::from(path),
                    head: None,
                    branch: None,
                    is_bare: false,
                    is_main: entries.is_empty(),
                });
            } else if let Some(e) = entry.as_mut() {
                if let Some(head) = line.strip_prefix("HEAD ") {
                    e.head = Some(head.to_string());
                } else if let Some(branch) = line.strip_prefix("branch ") {
                    e.branch = Some(branch.trim_start_matches("refs/heads/").to_string());
                } else if line == "bare" {
                    e.is_bare = true;
                }
            }
        }
        if let Some(e) = entry {
            entries.push(e);
        }
    }
    entries
}

pub fn list_worktrees(repo: &Path) -> Result<Vec<GitWorktreeEntry>> {
    Ok(parse_worktree_list(&run_git(repo, &["worktree", "list", "--porcelain"])?))
}

pub fn current_branch(path: &Path) -> Option<String> {
    run_git(path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolves the ref new worktrees branch from: origin/HEAD, then main/master, then HEAD.
pub fn default_base_ref(repo: &Path) -> String {
    if let Ok(r) = run_git(repo, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]) {
        let r = r.trim();
        if !r.is_empty() {
            return r.to_string();
        }
    }
    for candidate in ["origin/main", "origin/master", "main", "master"] {
        if run_git(repo, &["rev-parse", "--verify", "--quiet", candidate]).is_ok() {
            return candidate.to_string();
        }
    }
    "HEAD".to_string()
}

pub fn add_worktree(repo: &Path, path: &Path, branch: &str, base_ref: &str) -> Result<()> {
    let path_str = path.to_string_lossy();
    run_git(repo, &["worktree", "add", "--no-track", "-b", branch, &path_str, base_ref])?;
    Ok(())
}

pub fn remove_worktree(repo: &Path, path: &Path, force: bool) -> Result<()> {
    let path_str = path.to_string_lossy();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path_str);
    run_git(repo, &args)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl FileStatus {
    pub fn letter(self) -> &'static str {
        match self {
            FileStatus::Modified => "M",
            FileStatus::Added => "A",
            FileStatus::Deleted => "D",
            FileStatus::Renamed => "R",
            FileStatus::Untracked => "U",
            FileStatus::Conflicted => "!",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub orig_path: Option<String>,
    pub status: FileStatus,
    pub staged: bool,
    pub unstaged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusSummary {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<ChangedFile>,
}

fn xy_status(c: u8) -> Option<FileStatus> {
    match c {
        b'M' | b'T' => Some(FileStatus::Modified),
        b'A' => Some(FileStatus::Added),
        b'D' => Some(FileStatus::Deleted),
        b'R' | b'C' => Some(FileStatus::Renamed),
        _ => None,
    }
}

/// Parses `git status --porcelain=v2 --branch -z`.
pub fn parse_status_v2(raw: &str) -> StatusSummary {
    let mut summary = StatusSummary::default();
    let mut records = raw.split('\0');
    while let Some(rec) = records.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(h) = rec.strip_prefix("# branch.head ") {
            summary.branch = (h != "(detached)").then(|| h.to_string());
        } else if let Some(u) = rec.strip_prefix("# branch.upstream ") {
            summary.upstream = Some(u.to_string());
        } else if let Some(ab) = rec.strip_prefix("# branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(a) = part.strip_prefix('+') {
                    summary.ahead = a.parse().unwrap_or(0);
                } else if let Some(b) = part.strip_prefix('-') {
                    summary.behind = b.parse().unwrap_or(0);
                }
            }
        } else if let Some(rest) = rec.strip_prefix("1 ") {
            let fields: Vec<&str> = rest.splitn(8, ' ').collect();
            if fields.len() == 8 {
                summary.files.push(ordinary_entry(fields[0], fields[7], None));
            }
        } else if let Some(rest) = rec.strip_prefix("2 ") {
            let fields: Vec<&str> = rest.splitn(9, ' ').collect();
            let orig = records.next().map(str::to_string);
            if fields.len() == 9 {
                summary.files.push(ordinary_entry(fields[0], fields[8], orig));
            }
        } else if let Some(rest) = rec.strip_prefix("u ") {
            if let Some(path) = rest.splitn(10, ' ').nth(9) {
                summary.files.push(ChangedFile {
                    path: path.to_string(),
                    orig_path: None,
                    status: FileStatus::Conflicted,
                    staged: false,
                    unstaged: true,
                });
            }
        } else if let Some(path) = rec.strip_prefix("? ") {
            summary.files.push(ChangedFile {
                path: path.to_string(),
                orig_path: None,
                status: FileStatus::Untracked,
                staged: false,
                unstaged: true,
            });
        }
    }
    summary
}

fn ordinary_entry(xy: &str, path: &str, orig_path: Option<String>) -> ChangedFile {
    let bytes = xy.as_bytes();
    let (x, y) = (bytes.first().copied().unwrap_or(b'.'), bytes.get(1).copied().unwrap_or(b'.'));
    ChangedFile {
        path: path.to_string(),
        orig_path,
        status: xy_status(x).or_else(|| xy_status(y)).unwrap_or(FileStatus::Modified),
        staged: x != b'.',
        unstaged: y != b'.',
    }
}

pub fn status(path: &Path) -> Result<StatusSummary> {
    Ok(parse_status_v2(&run_git(
        path,
        &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"],
    )?))
}

/// Diff of a file against HEAD (staged + unstaged); untracked files diff against /dev/null.
pub fn file_diff(path: &Path, file: &ChangedFile) -> Result<String> {
    if file.status == FileStatus::Untracked {
        let output = git_command()
            .args(["diff", "--no-color", "--no-index", "--", null_device(), &file.path])
            .current_dir(path)
            .output()?;
        // --no-index exits 1 when files differ.
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let head_exists = run_git(path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let base = if head_exists { "HEAD" } else { "--cached" };
    run_git(path, &["diff", "--no-color", "-M", base, "--", &file.path])
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

pub fn stage(path: &Path, file: &str) -> Result<()> {
    run_git(path, &["add", "-A", "--", file]).map(|_| ())
}

pub fn unstage(path: &Path, file: &str) -> Result<()> {
    run_git(path, &["restore", "--staged", "--", file]).map(|_| ())
}

pub fn commit(path: &Path, message: &str) -> Result<()> {
    run_git(path, &["commit", "-m", message]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_worktree_porcelain() {
        let raw = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /wt/feat\nHEAD def\nbranch refs/heads/feat/x\n\nworktree /wt/det\nHEAD 123\ndetached\n\n";
        let list = parse_worktree_list(raw);
        assert_eq!(list.len(), 3);
        assert!(list[0].is_main && !list[1].is_main);
        assert_eq!(list[1].branch.as_deref(), Some("feat/x"));
        assert_eq!(list[2].branch, None);
    }

    #[test]
    fn parses_status_v2_with_renames_and_paths_with_spaces() {
        let raw = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/a file.rs\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 a b c conflict.rs\0\
? new dir/x.txt\0";
        let s = parse_status_v2(raw);
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!((s.ahead, s.behind), (2, 1));
        assert_eq!(s.files.len(), 4);
        assert_eq!(s.files[0].path, "src/a file.rs");
        assert!(s.files[0].unstaged && !s.files[0].staged);
        assert_eq!(s.files[1].status, FileStatus::Renamed);
        assert_eq!(s.files[1].orig_path.as_deref(), Some("old.rs"));
        assert_eq!(s.files[2].status, FileStatus::Conflicted);
        assert_eq!(s.files[3].path, "new dir/x.txt");
    }
}
