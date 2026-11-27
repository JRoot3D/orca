use gpui::{
    App, ClickEvent, ClipboardItem, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_component::scroll::ScrollableElement;
use gpui_component::{Icon, IconName, Sizable};
use orca_core::model::{Repo, RepoKind, Workspace};

use crate::state::AppState;
use crate::theme;

pub enum SidebarEvent {
    NewWorkspace { repo_id: Option<String> },
    AddRepo,
    OpenSettings,
    DeleteWorkspace { workspace_id: String },
}

pub struct Sidebar {
    state: Entity<AppState>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }

    fn emitter(cx: &Context<Self>, make: fn() -> SidebarEvent) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let this = cx.entity().downgrade();
        move |_, _, cx| emit(&this, make(), cx)
    }

    fn render_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        div()
            .flex()
            .items_center()
            .h(px(36.))
            .px_3()
            .gap_1()
            .border_b_1()
            .border_color(t.border)
            .child(div().flex_1().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Orca"))
            .child(
                Button::new("sidebar-new-workspace")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip("New workspace")
                    .on_click(Self::emitter(cx, || SidebarEvent::NewWorkspace { repo_id: None })),
            )
            .child(
                Button::new("sidebar-add-repo")
                    .ghost()
                    .xsmall()
                    .icon(IconName::FolderOpen)
                    .tooltip("Add repository")
                    .on_click(Self::emitter(cx, || SidebarEvent::AddRepo)),
            )
    }

    fn render_repo(&self, repo: &Repo, state: &AppState, cx: &Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let collapsed = state.persisted.ui.collapsed_repo_ids.iter().any(|id| id == &repo.id);
        let group: SharedString = format!("repo-row-{}", repo.id).into();
        let weak = cx.entity().downgrade();
        let app_state = self.state.clone();

        let header = {
            let repo_id = repo.id.clone();
            let toggle_state = self.state.clone();
            let add_id = repo.id.clone();
            div()
                .id(SharedString::from(format!("repo-{}", repo.id)))
                .group(group.clone())
                .flex()
                .items_center()
                .gap_1()
                .h(px(26.))
                .px_2()
                .mx_1()
                .rounded_sm()
                .cursor_pointer()
                .text_xs()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.muted_foreground)
                .hover(|s| s.bg(t.sidebar_accent))
                .on_click(move |_, _, cx| {
                    toggle_state.update(cx, |s, cx| s.toggle_collapsed(&repo_id, cx));
                })
                .child(
                    Icon::new(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown })
                        .xsmall()
                        .text_color(t.muted_foreground),
                )
                .when(repo.kind == RepoKind::Folder, |d| {
                    d.child(Icon::new(IconName::Folder).xsmall().text_color(t.muted_foreground))
                })
                .child(div().flex_1().min_w_0().truncate().child(repo.display_name.clone()))
                .child(
                    div().opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).child(
                        Button::new(SharedString::from(format!("repo-add-{}", repo.id)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Plus)
                            .tooltip("New workspace")
                            .on_click({
                                let weak = weak.clone();
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    emit(&weak, SidebarEvent::NewWorkspace { repo_id: Some(add_id.clone()) }, cx);
                                }
                            }),
                    ),
                )
                .context_menu({
                    let repo_id = repo.id.clone();
                    move |menu: PopupMenu, _, _| {
                        let new_id = repo_id.clone();
                        let weak = weak.clone();
                        let refresh_state = app_state.clone();
                        let remove_state = app_state.clone();
                        let remove_id = repo_id.clone();
                        menu.item(PopupMenuItem::new("New workspace").icon(IconName::Plus).on_click(move |_, _, cx| {
                            emit(&weak, SidebarEvent::NewWorkspace { repo_id: Some(new_id.clone()) }, cx)
                        }))
                        .item(PopupMenuItem::new("Refresh").on_click(move |_, _, cx| {
                            refresh_state.update(cx, |s, cx| s.refresh_all(cx));
                        }))
                        .separator()
                        .item(PopupMenuItem::new("Remove repository").icon(IconName::Delete).on_click(move |_, _, cx| {
                            remove_state.update(cx, |s, cx| s.remove_repo(&remove_id, cx));
                        }))
                    }
                })
        };

        let rows = if collapsed {
            Vec::new()
        } else {
            state.sorted_workspaces(&repo.id).into_iter().map(|w| self.render_workspace(&w, repo, state, cx).into_any_element()).collect()
        };

        div().flex().flex_col().pb_1().child(header).children(rows)
    }

    fn render_workspace(&self, ws: &Workspace, repo: &Repo, state: &AppState, cx: &Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let label = state.workspace_label(ws);
        let branch = ws.branch.clone().filter(|b| b != &label);
        let is_main_label = label == "main";
        let meta = state.meta(&ws.id);
        let pinned = meta.is_some_and(|m| m.is_pinned);
        let active = state.active_workspace_id() == Some(ws.id.as_str());
        let deletable = repo.kind == RepoKind::Git && !ws.is_main;
        let app_state = self.state.clone();
        let weak = cx.entity().downgrade();
        let id = ws.id.clone();
        let path = ws.path.display().to_string();

        div()
            .id(SharedString::from(format!("ws-{}", ws.id)))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(26.))
            .pl(px(26.))
            .pr_2()
            .mx_1()
            .rounded_sm()
            .cursor_pointer()
            .text_sm()
            .text_color(t.sidebar_foreground)
            .when(active, |d| d.bg(t.sidebar_accent))
            .when(!active, |d| d.hover(|s| s.bg(t.sidebar_accent)))
            .on_click({
                let state = self.state.clone();
                let id = id.clone();
                move |_, _, cx| state.update(cx, |s, cx| s.set_active(&id, cx))
            })
            .child(div().flex_shrink().min_w_0().truncate().child(label))
            .when_some(branch, |d, b| {
                d.child(div().flex_shrink().min_w_0().truncate().text_xs().text_color(t.muted_foreground).child(b))
            })
            .child(div().flex_1())
            .when(pinned, |d| d.child(Icon::new(IconName::Star).xsmall().text_color(t.muted_foreground)))
            .when(ws.is_main && ws.kind == RepoKind::Git && !is_main_label, |d| {
                d.child(
                    div()
                        .px_1()
                        .rounded_sm()
                        .border_1()
                        .border_color(t.border)
                        .text_size(px(10.))
                        .text_color(t.muted_foreground)
                        .child("main"),
                )
            })
            .context_menu(move |menu: PopupMenu, _, _| {
                let pin_state = app_state.clone();
                let archive_state = app_state.clone();
                let pin_id = id.clone();
                let archive_id = id.clone();
                let delete_id = id.clone();
                let path = path.clone();
                let weak = weak.clone();
                menu.item(PopupMenuItem::new(if pinned { "Unpin" } else { "Pin" }).icon(IconName::Star).on_click(
                    move |_, _, cx| {
                        pin_state.update(cx, |s, cx| s.update_meta(&pin_id, cx, |m| m.is_pinned = !pinned));
                    },
                ))
                .item(PopupMenuItem::new("Copy path").icon(IconName::Copy).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                }))
                .item(PopupMenuItem::new("Archive").icon(IconName::Inbox).on_click(move |_, _, cx| {
                    archive_state.update(cx, |s, cx| s.update_meta(&archive_id, cx, |m| m.is_archived = true));
                }))
                .when(deletable, |menu| {
                    menu.separator().item(PopupMenuItem::new("Delete workspace").icon(IconName::Delete).on_click(
                        move |_, _, cx| emit(&weak, SidebarEvent::DeleteWorkspace { workspace_id: delete_id.clone() }, cx),
                    ))
                })
            })
    }

    fn render_empty(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .px_4()
            .py_8()
            .text_sm()
            .text_color(t.muted_foreground)
            .child("No repositories yet")
            .child(
                Button::new("sidebar-empty-add-repo")
                    .small()
                    .icon(IconName::FolderOpen)
                    .label("Add repository")
                    .on_click(Self::emitter(cx, || SidebarEvent::AddRepo)),
            )
    }
}

fn emit(this: &WeakEntity<Sidebar>, event: SidebarEvent, cx: &mut App) {
    let _ = this.update(cx, |_, cx| cx.emit(event));
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let state = self.state.read(cx);
        let repos = state.persisted.repos.clone();
        let creating = state.creating.clone();
        let body = if repos.is_empty() {
            vec![self.render_empty(cx).into_any_element()]
        } else {
            repos.iter().map(|r| self.render_repo(r, state, cx).into_any_element()).collect()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(t.sidebar)
            .text_color(t.sidebar_foreground)
            .border_r_1()
            .border_color(t.border)
            .child(self.render_header(cx))
            .child(
                div().flex_1().min_h_0().child(
                    div()
                        .id("sidebar-list")
                        .size_full()
                        .py_1()
                        .flex()
                        .flex_col()
                        .children(body)
                        .when_some(creating, |d, name| {
                            d.child(
                                div()
                                    .h(px(26.))
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .text_sm()
                                    .text_color(t.muted_foreground)
                                    .child(format!("Creating {name}…")),
                            )
                        })
                        .overflow_y_scrollbar(),
                ),
            )
            .child(
                div().flex().items_center().h(px(36.)).px_2().border_t_1().border_color(t.border).child(
                    Button::new("sidebar-settings")
                        .ghost()
                        .small()
                        .icon(IconName::Settings)
                        .label("Settings")
                        .on_click(Self::emitter(cx, || SidebarEvent::OpenSettings)),
                ),
            )
    }
}
