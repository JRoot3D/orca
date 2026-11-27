use std::path::PathBuf;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Render, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use gpui_component::{Disableable, IconName, Sizable, h_flex, v_flex};
use orca_core::agents::{self, AgentSpec};
use orca_core::model::RepoKind;
use orca_core::settings::{BranchPrefix, ThemeMode};

use crate::state::AppState;
use crate::theme;

pub enum ModalEvent {
    Dismiss,
}

const CARD_WIDTH: f32 = 520.;

fn card<V: EventEmitter<ModalEvent>>(
    title: &'static str,
    body: impl IntoElement,
    footer: impl IntoElement,
    cx: &mut Context<V>,
) -> Div {
    let t = theme::tokens(cx);
    v_flex()
        .w(px(CARD_WIDTH))
        .max_h(px(640.))
        .bg(t.card)
        .border_1()
        .border_color(t.border)
        .rounded_lg()
        .shadow_lg()
        .text_color(t.foreground)
        .text_size(px(13.))
        .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                cx.emit(ModalEvent::Dismiss);
                cx.stop_propagation();
            }
        }))
        .child(
            h_flex()
                .justify_between()
                .px_4()
                .pt_3()
                .pb_2()
                .child(div().text_size(px(14.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(
                    Button::new("modal-close")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ModalEvent::Dismiss))),
                ),
        )
        .child(div().id("modal-body").flex_1().min_h_0().overflow_y_scroll().px_4().py_2().child(body))
        .child(
            h_flex()
                .justify_end()
                .gap_2()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(t.border)
                .child(footer),
        )
}

fn field_label(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).text_color(theme::tokens(cx).muted_foreground).child(text.into())
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(11.5)).text_color(theme::tokens(cx).muted_foreground).child(text.into())
}

fn section(title: &'static str, cx: &App) -> Div {
    let t = theme::tokens(cx);
    v_flex()
        .gap_2()
        .pb_3()
        .mb_3()
        .border_b_1()
        .border_color(t.border)
        .child(div().text_size(px(12.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.foreground).child(title))
}

fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool, cx: &App) -> Stateful<Div> {
    let t = theme::tokens(cx);
    let (bg, fg, border) = if selected { (t.accent, t.accent_foreground, t.ring) } else { (t.card, t.muted_foreground, t.border) };
    div()
        .id(id.into())
        .px_2()
        .py(px(3.))
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(t.secondary).text_color(t.foreground))
        .child(label.into())
}

pub(crate) fn spawn_agent_detection<V: 'static>(
    cx: &mut Context<V>,
    on_done: impl FnOnce(&mut V, Vec<&'static AgentSpec>, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let found = cx
            .background_spawn(async { agents::AGENTS.iter().filter(|a| agents::is_installed(a)).collect::<Vec<_>>() })
            .await;
        let _ = this.update(cx, |this, cx| {
            on_done(this, found, cx);
            cx.notify();
        });
    })
    .detach();
}

fn expand_home(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
        if let Some(home) = home_dir() {
            return if raw.len() <= 2 { home } else { home.join(&raw[2..]) };
        }
    }
    PathBuf::from(raw)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| orca_core::settings::default_workspace_dir().parent().and_then(|p| p.parent()).map(PathBuf::from))
}

fn name_from_prompt(prompt: &str) -> Option<String> {
    let words: Vec<String> = prompt
        .split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect::<String>().to_lowercase())
        .filter(|w| !w.is_empty())
        .take(5)
        .collect();
    (!words.is_empty()).then(|| words.join("-"))
}

pub struct NewWorkspaceModal {
    state: Entity<AppState>,
    repo_id: Option<String>,
    name_input: Entity<InputState>,
    prompt_input: Entity<InputState>,
    installed: Option<Vec<&'static AgentSpec>>,
    agent: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModalEvent> for NewWorkspaceModal {}

impl NewWorkspaceModal {
    pub fn new(state: Entity<AppState>, repo_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (repo_id, preferred) = {
        let s = state.read(cx);
        let is_git = |id: &str| s.repo(id).is_some_and(|r| r.kind == RepoKind::Git);
        let active_repo = s.active_workspace_id().and_then(|id| s.workspace(id)).map(|w| w.repo_id.clone());
        let repo_id = repo_id
            .filter(|id| is_git(id))
            .or(active_repo.filter(|id| is_git(id)))
            .or_else(|| s.persisted.repos.iter().find(|r| r.kind == RepoKind::Git).map(|r| r.id.clone()));
        (repo_id, s.settings().default_tui_agent.clone())
        };

        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Workspace name (optional)"));
        let prompt_input = cx.new(|cx| {
            InputState::new(window, cx).multi_line(true).auto_grow(3, 8).placeholder("What should the agent do?")
        });
        let subscriptions = vec![
            cx.subscribe_in(&name_input, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.submit(window, cx);
                }
            }),
            cx.subscribe_in(&prompt_input, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { secondary: true } = ev {
                    this.submit(window, cx);
                }
            }),
            cx.observe(&state, |_, _, cx| cx.notify()),
        ];
        name_input.update(cx, |input, cx| input.focus(window, cx));

        spawn_agent_detection(cx, move |this: &mut Self, found, _| {
            this.agent = preferred
                .filter(|id| found.iter().any(|a| a.id == id.as_str()))
                .or_else(|| found.first().map(|a| a.id.to_string()));
            this.installed = Some(found);
        });

        Self { state, repo_id, name_input, prompt_input, installed: None, agent: None, _subscriptions: subscriptions }
    }

    fn can_create(&self, cx: &App) -> bool {
        self.state.read(cx).creating.is_none() && self.repo_id.as_deref().is_some_and(|id| self.state.read(cx).repo(id).is_some())
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_create(cx) {
            return;
        }
        let Some(repo_id) = self.repo_id.clone() else { return };
        let prompt = self.prompt_input.read(cx).value().trim().to_string();
        let typed = self.name_input.read(cx).value().trim().to_string();
        let name = if !typed.is_empty() { typed } else { name_from_prompt(&prompt).unwrap_or_else(|| "workspace".into()) };
        let prompt = (!prompt.is_empty()).then_some(prompt);
        let agent = self.agent.clone();
        self.state.update(cx, |s, cx| s.create_workspace(&repo_id, name, agent, prompt, cx));
        cx.emit(ModalEvent::Dismiss);
    }

    fn render_repos(&self, cx: &mut Context<Self>) -> AnyElement {
        let repos: Vec<(String, String)> = self
            .state
            .read(cx)
            .persisted
            .repos
            .iter()
            .filter(|r| r.kind == RepoKind::Git)
            .map(|r| (r.id.clone(), r.display_name.clone()))
            .collect();
        if repos.is_empty() {
            return hint("Add a git repository first to create workspaces.", cx).into_any_element();
        }
        h_flex()
            .flex_wrap()
            .gap_1p5()
            .children(repos.into_iter().enumerate().map(|(i, (id, label))| {
                let selected = self.repo_id.as_deref() == Some(id.as_str());
                chip(("repo", i), label, selected, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.repo_id = Some(id.clone());
                    cx.notify();
                }))
            }))
            .into_any_element()
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(installed) = &self.installed else {
            return hint("Detecting installed agents…", cx).into_any_element();
        };
        let mut options: Vec<(Option<String>, String)> =
            installed.iter().map(|a| (Some(a.id.to_string()), a.display_name.to_string())).collect();
        options.push((None, "No agent (terminal)".into()));
        h_flex()
            .flex_wrap()
            .gap_1p5()
            .children(options.into_iter().enumerate().map(|(i, (id, label))| {
                chip(("agent", i), label, self.agent == id, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.agent = id.clone();
                    cx.notify();
                }))
            }))
            .into_any_element()
    }
}

impl Focusable for NewWorkspaceModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name_input.focus_handle(cx)
    }
}

impl Render for NewWorkspaceModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let creating = self.state.read(cx).creating.is_some();
        let enabled = self.can_create(cx);
        let body = v_flex()
            .gap_3()
            .child(v_flex().gap_1p5().child(field_label("Repository", cx)).child(self.render_repos(cx)))
            .child(v_flex().gap_1p5().child(field_label("Name", cx)).child(Input::new(&self.name_input).small()))
            .child(
                v_flex()
                    .gap_1p5()
                    .child(field_label("Prompt", cx))
                    .child(Input::new(&self.prompt_input).small())
                    .child(hint("Ctrl/Cmd+Enter to create. Leave empty to start the agent without a prompt.", cx)),
            )
            .child(v_flex().gap_1p5().child(field_label("Agent", cx)).child(self.render_agents(cx)));
        let footer = h_flex()
            .gap_2()
            .child(
                Button::new("cancel")
                    .ghost()
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ModalEvent::Dismiss))),
            )
            .child(
                Button::new("create")
                    .primary()
                    .small()
                    .label(if creating { "Creating…" } else { "Create workspace" })
                    .loading(creating)
                    .disabled(!enabled)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            );
        card("New workspace", body, footer, cx)
    }
}

pub struct AddRepoModal {
    state: Entity<AppState>,
    path_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModalEvent> for AddRepoModal {}

impl AddRepoModal {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut prefill = home_dir().map(|p| p.display().to_string()).unwrap_or_default();
        if !prefill.is_empty() && !prefill.ends_with(std::path::MAIN_SEPARATOR) {
            prefill.push(std::path::MAIN_SEPARATOR);
        }
        let path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Path to a repository or folder").default_value(prefill));
        let subscriptions = vec![cx.subscribe_in(&path_input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.submit(window, cx);
            }
        })];
        path_input.update(cx, |input, cx| input.focus(window, cx));
        Self { state, path_input, _subscriptions: subscriptions }
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        let input = self.path_input.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = input.update_in(cx, |input, window, cx| input.set_value(path.display().to_string(), window, cx));
        })
        .detach();
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.path_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        let path = expand_home(&raw);
        self.state.update(cx, |s, cx| s.add_repo(path, cx));
        cx.emit(ModalEvent::Dismiss);
    }
}

impl Focusable for AddRepoModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.path_input.focus_handle(cx)
    }
}

impl Render for AddRepoModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = v_flex()
            .gap_1p5()
            .child(field_label("Path", cx))
            .child(
                h_flex().gap_2().child(div().flex_1().child(Input::new(&self.path_input).small())).child(
                    Button::new("browse")
                        .outline()
                        .small()
                        .icon(IconName::FolderOpen)
                        .label("Browse…")
                        .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
                ),
            )
            .child(hint("Git repositories show all their worktrees; other folders open as a single workspace.", cx));
        let footer = h_flex()
            .gap_2()
            .child(
                Button::new("cancel")
                    .ghost()
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ModalEvent::Dismiss))),
            )
            .child(
                Button::new("add")
                    .primary()
                    .small()
                    .label("Add")
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            );
        card("Add repository", body, footer, cx)
    }
}

pub struct SettingsModal {
    state: Entity<AppState>,
    font_input: Entity<InputState>,
    shell_input: Entity<InputState>,
    dir_input: Entity<InputState>,
    prefix_input: Entity<InputState>,
    installed: Option<Vec<&'static AgentSpec>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModalEvent> for SettingsModal {}

impl SettingsModal {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = state.read(cx).settings().clone();
        let font_input = cx.new(|cx| InputState::new(window, cx).default_value(settings.terminal_font_family.clone()));
        let shell_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("Default: {}", settings.resolve_shell()))
                .default_value(settings.terminal_default_shell.clone())
        });
        let dir_input =
            cx.new(|cx| InputState::new(window, cx).default_value(settings.workspace_dir.display().to_string()));
        let prefix_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("e.g. feature").default_value(settings.branch_prefix_custom.clone())
        });

        let commit = |input: &Entity<InputState>,
                      window: &Window,
                      cx: &mut Context<Self>,
                      apply: fn(&mut orca_core::settings::Settings, String)| {
            cx.subscribe_in(input, window, move |this, input, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    let value = input.read(cx).value().to_string();
                    this.state.update(cx, |s, cx| s.update_settings(cx, |st| apply(st, value)));
                }
            })
        };
        let subscriptions = vec![
            commit(&font_input, window, cx, |s, v| {
                if !v.trim().is_empty() {
                    s.terminal_font_family = v.trim().to_string();
                }
            }),
            commit(&shell_input, window, cx, |s, v| s.terminal_default_shell = v.trim().to_string()),
            commit(&dir_input, window, cx, |s, v| {
                if !v.trim().is_empty() {
                    s.workspace_dir = expand_home(&v);
                }
            }),
            commit(&prefix_input, window, cx, |s, v| s.branch_prefix_custom = v.trim().to_string()),
            cx.observe(&state, |_, _, cx| cx.notify()),
        ];
        font_input.update(cx, |input, cx| input.focus(window, cx));
        spawn_agent_detection(cx, |this: &mut Self, found, _| this.installed = Some(found));

        Self { state, font_input, shell_input, dir_input, prefix_input, installed: None, _subscriptions: subscriptions }
    }

    fn update(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut orca_core::settings::Settings)) {
        self.state.update(cx, |s, cx| s.update_settings(cx, f));
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> Div {
        let mode = self.state.read(cx).settings().theme;
        let options = [(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")];
        section("Appearance", cx).child(
            h_flex().justify_between().child(field_label("Theme", cx)).child(h_flex().gap_1p5().children(options.map(
                |(m, label)| {
                    chip(label, label, mode == m, cx).on_click(cx.listener(move |this, _, window, cx| {
                        this.update(cx, |s| s.theme = m);
                        theme::apply(m, Some(window), cx);
                    }))
                },
            ))),
        )
    }

    fn render_terminal(&self, cx: &mut Context<Self>) -> Div {
        let size = self.state.read(cx).settings().terminal_font_size;
        let t = theme::tokens(cx);
        let step = |delta: f32| {
            move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.update(cx, |s| s.terminal_font_size = (s.terminal_font_size.round() + delta).clamp(9., 32.));
            }
        };
        section("Terminal", cx)
            .child(v_flex().gap_1p5().child(field_label("Font family", cx)).child(Input::new(&self.font_input).small()))
            .child(
                h_flex().justify_between().child(field_label("Font size", cx)).child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("font-dec")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Minus)
                                .disabled(size <= 9.)
                                .on_click(cx.listener(step(-1.))),
                        )
                        .child(div().w(px(32.)).text_center().text_color(t.foreground).child(format!("{}", size.round())))
                        .child(
                            Button::new("font-inc")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .disabled(size >= 32.)
                                .on_click(cx.listener(step(1.))),
                        ),
                ),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(field_label("Default shell", cx))
                    .child(Input::new(&self.shell_input).small())
                    .child(hint("Leave empty to use the system shell.", cx)),
            )
    }

    fn render_workspaces(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.state.read(cx).settings();
        let nest = settings.nest_workspaces;
        let prefix = settings.branch_prefix;
        let options =
            [(BranchPrefix::GitUsername, "Git username"), (BranchPrefix::Custom, "Custom"), (BranchPrefix::None, "None")];
        section("Workspaces", cx)
            .child(
                v_flex()
                    .gap_1p5()
                    .child(field_label("Workspace directory", cx))
                    .child(Input::new(&self.dir_input).small())
                    .child(hint("New worktrees are created here.", cx)),
            )
            .child(
                h_flex().justify_between().child(field_label("Nest under repository name", cx)).child(
                    Switch::new("nest-workspaces")
                        .small()
                        .checked(nest)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            let checked = *checked;
                            this.update(cx, |s| s.nest_workspaces = checked);
                        })),
                ),
            )
            .child(
                h_flex().justify_between().child(field_label("Branch prefix", cx)).child(
                    h_flex().gap_1p5().children(options.map(|(p, label)| {
                        chip(label, label, prefix == p, cx).on_click(cx.listener(move |this, _, _, cx| {
                            this.update(cx, |s| s.branch_prefix = p);
                        }))
                    })),
                ),
            )
            .when(prefix == BranchPrefix::Custom, |el| el.child(Input::new(&self.prefix_input).small()))
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> Div {
        let current = self.state.read(cx).settings().default_tui_agent.clone();
        let body = match &self.installed {
            None => hint("Detecting installed agents…", cx).into_any_element(),
            Some(installed) => {
                let mut options: Vec<(Option<String>, String)> =
                    installed.iter().map(|a| (Some(a.id.to_string()), a.display_name.to_string())).collect();
                options.push((None, "None".into()));
                h_flex()
                    .flex_wrap()
                    .gap_1p5()
                    .children(options.into_iter().enumerate().map(|(i, (id, label))| {
                        chip(("default-agent", i), label, current == id, cx).on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.update(cx, |s| s.default_tui_agent = id);
                        }))
                    }))
                    .into_any_element()
            }
        };
        section("Agents", cx).border_b_0().mb_0().child(field_label("Default agent", cx)).child(body)
    }
}

impl Focusable for SettingsModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.font_input.focus_handle(cx)
    }
}

impl Render for SettingsModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = v_flex()
            .child(self.render_appearance(cx))
            .child(self.render_terminal(cx))
            .child(self.render_workspaces(cx))
            .child(self.render_agents(cx));
        let footer = Button::new("done")
            .primary()
            .small()
            .label("Done")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ModalEvent::Dismiss)));
        card("Settings", body, footer, cx)
    }
}
