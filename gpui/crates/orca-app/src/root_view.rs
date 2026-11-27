use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{
    AnyView, App, AppContext, Application, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions,
    div, hsla, prelude::FluentBuilder, px, size,
};
use gpui_component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_component::dialog::DialogButtonProps;
use gpui_component::notification::Notification;
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::{IconName, Root, Sizable, WindowExt, h_flex, v_flex};
use orca_core::agents;
use orca_core::settings::ThemeMode;
use orca_terminal::palette::TerminalPalette;

use crate::actions::{self, AddRepo, NewWorkspace, OpenSettings, Quit, RefreshWorkspaces, ToggleSidebar, ToggleSourceControl};
use crate::diff_view::DiffView;
use crate::modals::{AddRepoModal, ModalEvent, NewWorkspaceModal, SettingsModal};
use crate::sidebar::{Sidebar, SidebarEvent};
use crate::source_control::{SourceControlEvent, SourceControlPanel};
use crate::state::{AppEvent, AppState};
use crate::terminal_view::TerminalStyle;
use crate::theme;
use crate::workspace_session::WorkspaceSession;

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    Application::new().with_assets(gpui_component_assets::Assets).run(|cx: &mut App| {
        gpui_component::init(cx);
        actions::bind(cx);
        let state = cx.new(AppState::load);
        theme::apply(state.read(cx).settings().theme, None, cx);

        let quit_state = state.clone();
        cx.on_action(move |_: &Quit, cx| {
            save(&quit_state, cx);
            cx.quit();
        });
        let close_state = state.clone();
        cx.on_window_closed(move |cx| {
            save(&close_state, cx);
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Orca".into()), ..Default::default() }),
            app_id: Some("orca-native".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| OrcaWindow::new(state.clone(), window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(err) = opened {
            eprintln!("orca: could not open window: {err:#}");
            cx.quit();
        }
    });
}

fn save(state: &Entity<AppState>, cx: &App) {
    if let Err(err) = state.read(cx).save_now() {
        eprintln!("orca: saving state failed: {err:#}");
    }
}

struct Modal {
    view: AnyView,
    _subscription: Subscription,
}

struct SourceControl {
    path: PathBuf,
    panel: Entity<SourceControlPanel>,
    _subscription: Subscription,
}

/// Window content: sidebar, the active workspace's terminals, and the source control panel.
pub struct OrcaWindow {
    state: Entity<AppState>,
    sidebar: Entity<Sidebar>,
    sessions: HashMap<String, Entity<WorkspaceSession>>,
    source_control: Option<SourceControl>,
    modal: Option<Modal>,
    sidebar_open: bool,
    style_key: (String, u32, u32, ThemeMode),
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl OrcaWindow {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sidebar = cx.new(|cx| Sidebar::new(state.clone(), cx));
        let subscriptions = vec![
            cx.observe_in(&state, window, |_, _, window, cx| cx.defer_in(window, |this, window, cx| this.sync(window, cx))),
            cx.subscribe_in(&state, window, Self::on_app_event),
            cx.subscribe_in(&sidebar, window, Self::on_sidebar_event),
        ];
        let focus = cx.focus_handle();
        focus.focus(window);
        let mut this = Self {
            style_key: style_key(&state, cx),
            state,
            sidebar,
            sessions: HashMap::new(),
            source_control: None,
            modal: None,
            sidebar_open: true,
            focus,
            _subscriptions: subscriptions,
        };
        this.sync(window, cx);
        this
    }

    fn terminal_style(&self, cx: &App) -> TerminalStyle {
        let s = self.state.read(cx).settings();
        TerminalStyle {
            font_family: s.terminal_font_family.clone(),
            font_size: s.terminal_font_size,
            line_height: s.terminal_line_height,
            palette: if s.theme == ThemeMode::Dark { TerminalPalette::dark() } else { TerminalPalette::light() },
        }
    }

    fn ensure_session(&mut self, workspace_id: &str, cx: &mut Context<Self>) -> Option<(Entity<WorkspaceSession>, bool)> {
        if let Some(session) = self.sessions.get(workspace_id) {
            return Some((session.clone(), false));
        }
        let path = self.state.read(cx).workspace(workspace_id)?.path.clone();
        let shell = self.state.read(cx).settings().resolve_shell();
        let style = self.terminal_style(cx);
        let id = workspace_id.to_string();
        let session = cx.new(|cx| WorkspaceSession::new(id.clone(), path, shell, style, cx));
        self.sessions.insert(id, session.clone());
        Some((session, true))
    }

    fn active_session(&self, cx: &App) -> Option<Entity<WorkspaceSession>> {
        self.state.read(cx).active_workspace_id().and_then(|id| self.sessions.get(id)).cloned()
    }

    /// Reconciles sessions, source control and terminal style with the app state.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        self.sessions.retain(|id, _| state.workspace(id).is_some());
        let active = state.active_workspace_id().and_then(|id| state.workspace(id)).map(|w| (w.id.clone(), w.path.clone()));

        if let Some((id, path)) = active {
            if let Some((session, created)) = self.ensure_session(&id, cx) {
                if created {
                    session.update(cx, |s, cx| s.open_terminal_tab(None, None, window, cx));
                }
            }
            if self.source_control.as_ref().is_none_or(|sc| sc.path != path) {
                let panel = cx.new(|cx| SourceControlPanel::new(path.clone(), window, cx));
                let subscription = cx.subscribe_in(&panel, window, |this, _, event: &SourceControlEvent, window, cx| match event {
                    SourceControlEvent::OpenDiff { title, diff } => this.open_diff(title.clone(), diff.clone(), window, cx),
                });
                self.source_control = Some(SourceControl { path, panel, _subscription: subscription });
            }
        } else {
            self.source_control = None;
        }

        let key = style_key(&self.state, cx);
        if key != self.style_key {
            self.style_key = key;
            let style = self.terminal_style(cx);
            for session in self.sessions.values() {
                session.update(cx, |s, cx| s.set_style(style.clone(), cx));
            }
        }
        cx.notify();
    }

    fn open_diff(&mut self, title: String, diff: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session(cx) else { return };
        let view = cx.new(|cx| DiffView::new(title.clone(), diff, cx));
        session.update(cx, |s, cx| s.open_diff(view, title, window, cx));
    }

    fn on_app_event(&mut self, _: &Entity<AppState>, event: &AppEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            AppEvent::WorkspaceCreated { workspace_id, agent, prompt } => {
                let Some((session, _)) = self.ensure_session(workspace_id, cx) else { return };
                let spec = agent.as_deref().and_then(agents::find_agent);
                session.update(cx, |s, cx| s.open_terminal_tab(spec, prompt.as_deref(), window, cx));
                cx.notify();
            }
            AppEvent::Error(message) => window.push_notification(Notification::error(message.clone()), cx),
        }
    }

    fn on_sidebar_event(&mut self, _: &Entity<Sidebar>, event: &SidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::NewWorkspace { repo_id } => self.open_new_workspace(repo_id.clone(), window, cx),
            SidebarEvent::AddRepo => self.open_add_repo(window, cx),
            SidebarEvent::OpenSettings => self.open_settings(window, cx),
            SidebarEvent::DeleteWorkspace { workspace_id } => self.confirm_delete(workspace_id.clone(), window, cx),
        }
    }

    fn confirm_delete(&mut self, workspace_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.read(cx).settings().skip_delete_worktree_confirm {
            self.delete_workspace(&workspace_id, cx);
            return;
        }
        let label = self.state.read(cx).workspace(&workspace_id).map(|w| self.state.read(cx).workspace_label(w)).unwrap_or_default();
        let this = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            let workspace_id = workspace_id.clone();
            dialog
                .title("Delete workspace?")
                .child(format!("The worktree \"{label}\" and its folder will be removed. Its branch is kept."))
                .confirm()
                .button_props(DialogButtonProps::default().ok_text("Delete").ok_variant(ButtonVariant::Danger))
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.delete_workspace(&workspace_id, cx));
                    true
                })
        });
    }

    fn delete_workspace(&mut self, workspace_id: &str, cx: &mut Context<Self>) {
        // Drop the session first so its shells no longer hold the worktree directory open.
        self.sessions.remove(workspace_id);
        self.state.update(cx, |s, cx| s.delete_workspace(workspace_id, false, cx));
    }

    fn show_modal<V>(&mut self, build: impl FnOnce(&mut Window, &mut Context<V>) -> V, window: &mut Window, cx: &mut Context<Self>)
    where
        V: Render + Focusable + EventEmitter<ModalEvent>,
    {
        let modal = cx.new(|cx| build(window, cx));
        let subscription = cx.subscribe_in(&modal, window, |this, _, event: &ModalEvent, window, cx| match event {
            ModalEvent::Dismiss => this.close_modal(window, cx),
        });
        modal.focus_handle(cx).focus(window);
        self.modal = Some(Modal { view: modal.into(), _subscription: subscription });
        cx.notify();
    }

    fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = None;
        self.focus_main(window, cx);
        cx.notify();
    }

    fn focus_main(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_session(cx) {
            Some(session) => session.focus_handle(cx).focus(window),
            None => self.focus.focus(window),
        }
    }

    fn open_new_workspace(&mut self, repo_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        self.show_modal(|window, cx| NewWorkspaceModal::new(state, repo_id, window, cx), window, cx);
    }

    fn open_add_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        self.show_modal(|window, cx| AddRepoModal::new(state, window, cx), window, cx);
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        self.show_modal(|window, cx| SettingsModal::new(state, window, cx), window, cx);
    }

    fn render_modal(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let modal = self.modal.as_ref()?;
        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0., 0., 0., 0.5))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_modal(window, cx)))
                .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(modal.view.clone())),
        )
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let has_repos = !self.state.read(cx).persisted.repos.is_empty();
        let hints = [
            ("Add repository", "o"),
            ("New workspace", "n"),
            ("Toggle sidebar", "b"),
            ("Toggle source control", "g"),
            ("Settings", ","),
        ];
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(t.background)
            .text_color(t.foreground)
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Welcome to Orca"))
            .child(div().text_size(px(13.)).text_color(t.muted_foreground).child(if has_repos {
                "Select a workspace in the sidebar, or create a new one."
            } else {
                "Add a repository to start running agents in parallel worktrees."
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("empty-add-repo")
                            .primary()
                            .small()
                            .icon(IconName::FolderOpen)
                            .label("Add repository")
                            .on_click(cx.listener(|this, _, window, cx| this.open_add_repo(window, cx))),
                    )
                    .when(has_repos, |d| {
                        d.child(
                            Button::new("empty-new-workspace")
                                .small()
                                .icon(IconName::Plus)
                                .label("New workspace")
                                .on_click(cx.listener(|this, _, window, cx| this.open_new_workspace(None, window, cx))),
                        )
                    }),
            )
            .child(v_flex().mt_4().gap_1p5().w(px(300.)).children(hints.into_iter().map(|(label, key)| {
                h_flex()
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(t.muted_foreground)
                    .child(label)
                    .child(
                        div()
                            .px_1p5()
                            .rounded_sm()
                            .border_1()
                            .border_color(t.border)
                            .bg(t.secondary)
                            .text_color(t.foreground)
                            .child(shortcut_label(key)),
                    )
            })))
    }
}

fn style_key(state: &Entity<AppState>, cx: &App) -> (String, u32, u32, ThemeMode) {
    let s = state.read(cx).settings();
    (s.terminal_font_family.clone(), s.terminal_font_size.to_bits(), s.terminal_line_height.to_bits(), s.theme)
}

fn shortcut_label(key: &str) -> String {
    let key = key.to_uppercase();
    if cfg!(target_os = "macos") { format!("⌘{key}") } else { format!("Ctrl+Shift+{key}") }
}

impl Render for OrcaWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let ui = self.state.read(cx).persisted.ui.clone();
        let session = self.active_session(cx);
        let has_workspace = session.is_some();
        let center = match session {
            Some(session) => session.into_any_element(),
            None => self.render_empty(cx).into_any_element(),
        };
        let right = self.source_control.as_ref().map(|sc| sc.panel.clone());
        let right_visible = ui.right_panel_open && has_workspace && right.is_some();
        let state = self.state.downgrade();
        let sidebar_open = self.sidebar_open;

        div()
            .id("orca-window")
            .key_context("OrcaWindow")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &NewWorkspace, window, cx| this.open_new_workspace(None, window, cx)))
            .on_action(cx.listener(|this, _: &AddRepo, window, cx| this.open_add_repo(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.sidebar_open = !this.sidebar_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSourceControl, _, cx| {
                this.state.update(cx, |s, cx| {
                    s.persisted.ui.right_panel_open = !s.persisted.ui.right_panel_open;
                    s.schedule_save(cx);
                    cx.notify();
                });
            }))
            .on_action(cx.listener(|this, _: &RefreshWorkspaces, _, cx| {
                this.state.update(cx, |s, cx| s.refresh_all(cx));
                if let Some(sc) = &this.source_control {
                    sc.panel.update(cx, |p, cx| p.refresh(cx));
                }
            }))
            .child(
                h_resizable("orca-main")
                    .on_resize(move |resizable, _, cx| {
                        let Some(width) = resizable.read(cx).sizes().first().copied() else { return };
                        if !sidebar_open || width <= px(0.) {
                            return;
                        }
                        let _ = state.update(cx, |s, cx| {
                            s.persisted.ui.sidebar_width = f32::from(width);
                            s.schedule_save(cx);
                        });
                    })
                    .child(
                        resizable_panel()
                            .size(px(ui.sidebar_width.clamp(180., 480.)))
                            .size_range(px(180.)..px(480.))
                            .visible(sidebar_open)
                            .child(self.sidebar.clone()),
                    )
                    .child(resizable_panel().child(div().size_full().min_w_0().child(center)))
                    .child(
                        resizable_panel()
                            .size(px(340.))
                            .size_range(px(240.)..px(720.))
                            .visible(right_visible)
                            .when_some(right, |p, panel| p.child(panel)),
                    ),
            )
            .children(self.render_modal(cx))
            .children(Root::render_dialog_layer(window, cx))
            .children(Root::render_notification_layer(window, cx))
    }
}
