use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use gpui::{AppContext, Context, EventEmitter, Subscription, Task};
use orca_core::model::{PersistedState, Repo, Workspace, WorkspaceMeta, now_ms};
use orca_core::settings::Settings;
use orca_core::store::{self, Store};
use orca_core::workspaces;

pub enum AppEvent {
    /// A workspace was created and should open with this agent and prompt.
    WorkspaceCreated { workspace_id: String, agent: Option<String>, prompt: Option<String> },
    Error(String),
}

/// Single source of truth for repos, workspaces and settings; persisted to disk.
pub struct AppState {
    pub persisted: PersistedState,
    pub workspaces_by_repo: HashMap<String, Vec<Workspace>>,
    pub creating: Option<String>,
    store: Store,
    save_task: Option<Task<()>>,
    _quit: Subscription,
}

impl EventEmitter<AppEvent> for AppState {}

impl AppState {
    pub fn load(cx: &mut Context<Self>) -> Self {
        let store = Store::new(&store::user_data_dir());
        let mut persisted = store.load();
        let first_run = !store.path().exists();
        if first_run && persisted.repos.is_empty() {
            persisted.repos = store::import_electron_repos().into_iter().filter(|r| r.path.is_dir()).collect();
        }
        // Covers quits that bypass the Quit action (dock/menu on macOS, OS session end).
        let quit = cx.on_app_quit(|this: &mut Self, _| {
            if let Err(err) = this.save_now() {
                eprintln!("orca: saving state failed: {err:#}");
            }
            async {}
        });
        let mut this =
            Self { persisted, workspaces_by_repo: HashMap::new(), creating: None, store, save_task: None, _quit: quit };
        this.refresh_all(cx);
        if first_run {
            this.schedule_save(cx);
        }
        this
    }

    pub fn settings(&self) -> &Settings {
        &self.persisted.settings
    }

    pub fn update_settings(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        f(&mut self.persisted.settings);
        self.schedule_save(cx);
        cx.notify();
    }

    pub fn repo(&self, id: &str) -> Option<&Repo> {
        self.persisted.repos.iter().find(|r| r.id == id)
    }

    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces_by_repo.values().flatten().find(|w| w.id == id)
    }

    pub fn meta(&self, workspace_id: &str) -> Option<&WorkspaceMeta> {
        self.persisted.workspace_meta.get(workspace_id)
    }

    pub fn workspace_label(&self, workspace: &Workspace) -> String {
        workspace.label(self.meta(&workspace.id))
    }

    pub fn active_workspace_id(&self) -> Option<&str> {
        self.persisted.ui.active_workspace_id.as_deref()
    }

    pub fn set_active(&mut self, workspace_id: &str, cx: &mut Context<Self>) {
        self.persisted.ui.active_workspace_id = Some(workspace_id.to_string());
        self.persisted.workspace_meta.entry(workspace_id.to_string()).or_default().last_activity_at = now_ms();
        self.schedule_save(cx);
        cx.notify();
    }

    /// Workspaces of a repo: pinned first, then main worktree, then most recently active.
    pub fn sorted_workspaces(&self, repo_id: &str) -> Vec<Workspace> {
        let mut list: Vec<Workspace> = self
            .workspaces_by_repo
            .get(repo_id)
            .into_iter()
            .flatten()
            .filter(|w| !self.meta(&w.id).is_some_and(|m| m.is_archived))
            .cloned()
            .collect();
        list.sort_by_key(|w| {
            let meta = self.meta(&w.id);
            (
                !meta.is_some_and(|m| m.is_pinned),
                !w.is_main,
                std::cmp::Reverse(meta.map(|m| m.last_activity_at).unwrap_or(0)),
            )
        });
        list
    }

    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let repos = self.persisted.repos.clone();
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_spawn(async move {
                    repos.iter().map(|r| (r.id.clone(), workspaces::try_list_workspaces(r))).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut next = HashMap::new();
                for (repo_id, result) in listed {
                    // A transient git failure keeps the previous listing so open sessions survive.
                    let list = match result {
                        Ok(list) => list,
                        Err(err) => {
                            eprintln!("orca: listing worktrees failed: {err:#}");
                            this.workspaces_by_repo.get(&repo_id).cloned().unwrap_or_default()
                        }
                    };
                    next.insert(repo_id, list);
                }
                this.workspaces_by_repo = next;
                if this.active_workspace_id().is_none_or(|id| this.workspace(id).is_none()) {
                    this.persisted.ui.active_workspace_id = this.first_workspace_id();
                    this.schedule_save(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn first_workspace_id(&self) -> Option<String> {
        self.persisted.repos.iter().find_map(|r| self.sorted_workspaces(&r.id).first().map(|w| w.id.clone()))
    }

    pub fn add_repo(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    workspaces::repo_from_path(&path).map(|repo| {
                        let listed = workspaces::list_workspaces(&repo);
                        (repo, listed)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((repo, listed)) => {
                    if this.persisted.repos.iter().any(|r| r.path == repo.path) {
                        cx.emit(AppEvent::Error(format!("{} is already added", repo.path.display())));
                        return;
                    }
                    if let Some(first) = listed.first() {
                        this.persisted.ui.active_workspace_id = Some(first.id.clone());
                    }
                    this.workspaces_by_repo.insert(repo.id.clone(), listed);
                    this.persisted.repos.push(repo);
                    this.schedule_save(cx);
                    cx.notify();
                }
                Err(err) => cx.emit(AppEvent::Error(err.to_string())),
            });
        })
        .detach();
    }

    /// Forgets the repo; files and worktrees on disk are untouched.
    pub fn remove_repo(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        self.persisted.repos.retain(|r| r.id != repo_id);
        self.workspaces_by_repo.remove(repo_id);
        let prefix = format!("{repo_id}::");
        self.persisted.workspace_meta.retain(|k, _| !k.starts_with(&prefix));
        if self.active_workspace_id().is_some_and(|id| id.starts_with(&prefix)) {
            self.persisted.ui.active_workspace_id = self.first_workspace_id();
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub fn toggle_collapsed(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        let list = &mut self.persisted.ui.collapsed_repo_ids;
        if let Some(i) = list.iter().position(|id| id == repo_id) {
            list.remove(i);
        } else {
            list.push(repo_id.to_string());
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub fn update_meta(&mut self, workspace_id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut WorkspaceMeta)) {
        f(self.persisted.workspace_meta.entry(workspace_id.to_string()).or_default());
        self.schedule_save(cx);
        cx.notify();
    }

    pub fn create_workspace(
        &mut self,
        repo_id: &str,
        name: String,
        agent: Option<String>,
        prompt: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo(repo_id).cloned() else { return };
        if self.creating.is_some() {
            return;
        }
        self.creating = Some(name.clone());
        cx.notify();
        let settings = self.persisted.settings.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let created = workspaces::create_worktree(&settings, &repo, &name, None)?;
                    let listed = workspaces::list_workspaces(&repo);
                    Ok::<_, anyhow::Error>((repo, created, listed))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.creating = None;
                match result {
                    Ok((repo, created, listed)) => {
                        let id = created.workspace.id.clone();
                        this.workspaces_by_repo.insert(repo.id.clone(), listed);
                        this.update_meta(&id, cx, |m| {
                            m.created_with_agent = agent.clone();
                            m.base_ref = Some(created.base_ref.clone());
                        });
                        this.set_active(&id, cx);
                        cx.emit(AppEvent::WorkspaceCreated { workspace_id: id, agent, prompt });
                    }
                    Err(err) => cx.emit(AppEvent::Error(format!("Could not create workspace: {err:#}"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_workspace(&mut self, workspace_id: &str, force: bool, cx: &mut Context<Self>) {
        let Some(ws) = self.workspace(workspace_id).cloned() else { return };
        let Some(repo) = self.repo(&ws.repo_id).cloned() else { return };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    workspaces::delete_worktree(&repo, &ws, force)?;
                    Ok::<_, anyhow::Error>((repo.id.clone(), workspaces::list_workspaces(&repo), ws.id))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok((repo_id, listed, ws_id)) => {
                        this.workspaces_by_repo.insert(repo_id.clone(), listed);
                        this.persisted.workspace_meta.remove(&ws_id);
                        if this.active_workspace_id() == Some(ws_id.as_str()) {
                            this.persisted.ui.active_workspace_id = this
                                .sorted_workspaces(&repo_id)
                                .first()
                                .map(|w| w.id.clone())
                                .or_else(|| this.first_workspace_id());
                        }
                        this.schedule_save(cx);
                    }
                    Err(err) => cx.emit(AppEvent::Error(format!("{err:#}"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Debounced so bursts of UI changes write the state file once.
    pub fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, _| {
                if let Err(err) = this.save_now() {
                    eprintln!("orca: saving state failed: {err:#}");
                }
            });
        }));
    }

    pub fn save_now(&self) -> Result<()> {
        self.store.save(&self.persisted)
    }
}
