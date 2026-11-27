use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, ElementId, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, Window, div, prelude::FluentBuilder, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement;
use gpui_component::{ActiveTheme, Disableable, Icon, IconName, Sizable, h_flex, v_flex};
use orca_core::git::{self, ChangedFile, FileStatus, StatusSummary};

use crate::theme;

const POLL_INTERVAL: Duration = Duration::from_secs(3);

pub enum SourceControlEvent {
    OpenDiff { title: String, diff: String },
}

enum RepoState {
    Loading,
    NotRepo,
    Ready(StatusSummary),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Staged,
    Changes,
}

pub struct SourceControlPanel {
    path: Arc<PathBuf>,
    state: RepoState,
    error: Option<String>,
    refreshing: bool,
    refresh_queued: bool,
    committing: bool,
    commit_input: Entity<InputState>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SourceControlEvent> for SourceControlPanel {}

impl SourceControlPanel {
    pub fn new(workspace_path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let commit_input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .auto_grow(2, 8)
                .placeholder("Commit message")
        });
        let subscriptions = vec![cx.subscribe_in(
            &commit_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { secondary: true } => this.commit(window, cx),
                _ => {}
            },
        )];
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        let mut panel = Self {
            path: Arc::new(workspace_path),
            state: RepoState::Loading,
            error: None,
            refreshing: false,
            refresh_queued: false,
            committing: false,
            commit_input,
            _poll: poll,
            _subscriptions: subscriptions,
        };
        panel.refresh(cx);
        panel
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.refresh_queued = false;
        let path = self.path.clone();
        let task = cx.background_spawn(async move {
            if !git::is_git_repo(&path) {
                return Ok(None);
            }
            git::status(&path).map(Some)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.refreshing = false;
                match result {
                    Ok(None) => this.state = RepoState::NotRepo,
                    Ok(Some(summary)) => {
                        if !matches!(&this.state, RepoState::Ready(s) if *s == summary) {
                            this.state = RepoState::Ready(summary);
                        }
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
                if this.refresh_queued {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Refreshes after the in-flight one so mutations are never shown stale.
    fn refresh_after_mutation(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            self.refresh_queued = true;
        } else {
            self.refresh(cx);
        }
    }

    fn run_git_op(
        &mut self,
        op: impl FnOnce(&Path) -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let path = self.path.clone();
        let task = cx.background_spawn(async move { op(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.error = result.err().map(|e| e.to_string());
                this.refresh_after_mutation(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn stage_files(&mut self, files: Vec<String>, cx: &mut Context<Self>) {
        self.run_git_op(
            move |path| files.iter().try_for_each(|f| git::stage(path, f)),
            cx,
        );
    }

    fn unstage_files(&mut self, files: Vec<String>, cx: &mut Context<Self>) {
        self.run_git_op(
            move |path| files.iter().try_for_each(|f| git::unstage(path, f)),
            cx,
        );
    }

    fn open_diff(&mut self, file: ChangedFile, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let task = cx.background_spawn(async move {
            let diff = git::file_diff(&path, &file);
            (file, diff)
        });
        cx.spawn(async move |this, cx| {
            let (file, result) = task.await;
            this.update(cx, |this, cx| match result {
                Ok(diff) => {
                    this.error = None;
                    cx.emit(SourceControlEvent::OpenDiff { title: file_name(&file.path).to_string(), diff });
                    cx.notify();
                }
                Err(e) => {
                    this.error = Some(e.to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn can_commit(&self, cx: &App) -> bool {
        !self.committing
            && !self.commit_input.read(cx).value().trim().is_empty()
            && matches!(&self.state, RepoState::Ready(s) if s.files.iter().any(|f| f.staged))
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        self.committing = true;
        let message = self.commit_input.read(cx).value().trim().to_string();
        let path = self.path.clone();
        let task = cx.background_spawn(async move { git::commit(&path, &message) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.committing = false;
                match result {
                    Ok(()) => {
                        this.error = None;
                        this.commit_input.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                this.refresh_after_mutation(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let summary = match &self.state {
            RepoState::Ready(s) => Some(s),
            _ => None,
        };
        let branch = summary
            .map(|s| s.branch.clone().unwrap_or_else(|| "HEAD (detached)".into()))
            .unwrap_or_default();
        h_flex()
            .flex_shrink_0()
            .h(px(36.))
            .px_2()
            .gap_1p5()
            .border_b_1()
            .border_color(t.border)
            .child(Icon::new(IconName::GitHub).xsmall().text_color(t.muted_foreground))
            .child(div().flex_1().min_w_0().truncate().text_sm().text_color(t.foreground).child(branch))
            .when_some(summary.filter(|s| s.upstream.is_some()), |el, s| {
                el.child(
                    h_flex()
                        .gap_1()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .when(s.ahead > 0, |el| el.child(format!("↑{}", s.ahead)))
                        .when(s.behind > 0, |el| el.child(format!("↓{}", s.behind)))
                        .when(s.ahead == 0 && s.behind == 0, |el| el.child("✓")),
                )
            })
            .child(
                Button::new("sc-refresh")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Redo)
                    .tooltip("Refresh")
                    .loading(self.refreshing && matches!(self.state, RepoState::Loading))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh_after_mutation(cx))),
            )
            .into_any_element()
    }

    fn render_section(
        &self,
        section: Section,
        files: Vec<ChangedFile>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::tokens(cx);
        let rows: Vec<AnyElement> = files.iter().map(|f| self.render_row(section, f.clone(), cx)).collect();
        let (title, action_label, action_icon) = match section {
            Section::Staged => ("Staged", "Unstage all", IconName::Minus),
            Section::Changes => ("Changes", "Stage all", IconName::Plus),
        };
        let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
        let group: SharedString = format!("sc-section-{title}").into();
        v_flex()
            .child(
                h_flex()
                    .id(ElementId::Name(format!("sc-header-{title}").into()))
                    .group(group.clone())
                    .h(px(26.))
                    .px_2()
                    .gap_1()
                    .text_xs()
                    .text_color(t.muted_foreground)
                    .child(div().flex_1().child(title.to_uppercase()))
                    .child(
                        div()
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .child(
                                Button::new(SharedString::from(format!("sc-all-{title}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(action_icon)
                                    .tooltip(action_label)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        let paths = paths.clone();
                                        match section {
                                            Section::Staged => this.unstage_files(paths, cx),
                                            Section::Changes => this.stage_files(paths, cx),
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .px_1()
                            .rounded_sm()
                            .bg(t.secondary)
                            .text_color(t.muted_foreground)
                            .child(files.len().to_string()),
                    ),
            )
            .children(rows)
            .into_any_element()
    }

    fn render_row(&self, section: Section, file: ChangedFile, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let key = match section {
            Section::Staged => "s",
            Section::Changes => "c",
        };
        let group: SharedString = format!("sc-row-{key}-{}", file.path).into();
        let name = file_name(&file.path).to_string();
        let dir = parent_dir(&file.path).to_string();
        let color = status_color(file.status, cx);
        let letter = file.status.letter();
        let path = file.path.clone();
        let (icon, tooltip) = match section {
            Section::Staged => (IconName::Minus, "Unstage"),
            Section::Changes => (IconName::Plus, "Stage"),
        };
        h_flex()
            .id(ElementId::Name(group.clone()))
            .group(group.clone())
            .h(px(24.))
            .pl_4()
            .pr_2()
            .gap_1p5()
            .text_sm()
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_accent))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_diff(file.clone(), cx)))
            .child(div().flex_shrink_0().text_color(t.foreground).child(name))
            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(t.muted_foreground).child(dir))
            .child(
                div().invisible().group_hover(group.clone(), |s| s.visible()).child(
                    Button::new(SharedString::from(format!("sc-op-{group}")))
                        .ghost()
                        .xsmall()
                        .icon(icon)
                        .tooltip(tooltip)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let paths = vec![path.clone()];
                            match section {
                                Section::Staged => this.unstage_files(paths, cx),
                                Section::Changes => this.stage_files(paths, cx),
                            }
                        })),
                ),
            )
            .child(div().flex_shrink_0().w(px(12.)).text_xs().text_color(color).child(letter))
            .into_any_element()
    }

    fn render_commit_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let enabled = self.can_commit(cx);
        v_flex()
            .flex_shrink_0()
            .p_2()
            .gap_1p5()
            .border_b_1()
            .border_color(t.border)
            .child(Input::new(&self.commit_input).small())
            .child(
                Button::new("sc-commit")
                    .primary()
                    .small()
                    .w_full()
                    .label("Commit")
                    .loading(self.committing)
                    .disabled(!enabled)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.commit(window, cx))),
            )
            .into_any_element()
    }

    fn render_empty(&self, message: &'static str, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .text_sm()
            .text_color(t.muted_foreground)
            .child(message)
            .into_any_element()
    }
}

impl Render for SourceControlPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let root = v_flex()
            .size_full()
            .bg(t.sidebar)
            .text_color(t.sidebar_foreground)
            .text_size(px(13.));
        let error = self.error.clone().map(|e| {
            div()
                .flex_shrink_0()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(t.destructive)
                .child(e)
        });
        let summary = match &self.state {
            RepoState::Loading => return root.child(self.render_empty("Loading…", cx)).children(error),
            RepoState::NotRepo => {
                return root.child(self.render_empty("Not a git repository", cx)).children(error);
            }
            RepoState::Ready(s) => s,
        };
        let staged: Vec<ChangedFile> = summary.files.iter().filter(|f| f.staged).cloned().collect();
        let unstaged: Vec<ChangedFile> = summary.files.iter().filter(|f| f.unstaged).cloned().collect();
        let header = self.render_header(cx);
        let commit_box = self.render_commit_box(cx);
        let body = if staged.is_empty() && unstaged.is_empty() {
            self.render_empty("No changes", cx)
        } else {
            let staged_section = (!staged.is_empty()).then(|| self.render_section(Section::Staged, staged, cx));
            let changes_section =
                (!unstaged.is_empty()).then(|| self.render_section(Section::Changes, unstaged, cx));
            div()
                .flex_1()
                .min_h_0()
                .child(
                    v_flex()
                        .id("sc-files")
                        .size_full()
                        .py_1()
                        .overflow_y_scrollbar()
                        .children(staged_section)
                        .children(changes_section),
                )
                .into_any_element()
        };
        root.child(header).child(commit_box).children(error).child(body)
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

/// Git decoration colors from `--git-decoration-*` in the Electron app's main.css.
fn status_color(status: FileStatus, cx: &App) -> Rgba {
    let dark = cx.theme().mode.is_dark();
    match status {
        FileStatus::Added | FileStatus::Untracked | FileStatus::Renamed => {
            if dark { rgb(0x73c991) } else { rgb(0x007100) }
        }
        FileStatus::Deleted => {
            if dark { rgb(0xc74e39) } else { rgb(0xad0707) }
        }
        FileStatus::Modified => {
            if dark { rgb(0xe2c08d) } else { rgb(0x895503) }
        }
        FileStatus::Conflicted => theme::tokens(cx).destructive,
    }
}
