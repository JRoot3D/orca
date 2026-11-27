use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext, Axis, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_component::{IconName, Sizable};
use orca_core::agents::{self, AgentSpec};

use crate::actions::{ClosePane, CloseTab, FocusNextPane, NewTab, NextTab, PrevTab, SplitDown, SplitRight};
use crate::diff_view::DiffView;
use crate::terminal_view::{TerminalEvent, TerminalStyle, TerminalView};
use orca_terminal::{TerminalSession, TerminalSize};
use crate::theme::tokens;

pub enum PaneNode {
    Leaf(Entity<TerminalView>),
    Split { axis: Axis, children: Vec<PaneNode> },
}

impl PaneNode {
    fn leaves(&self, out: &mut Vec<Entity<TerminalView>>) {
        match self {
            PaneNode::Leaf(t) => out.push(t.clone()),
            PaneNode::Split { children, .. } => children.iter().for_each(|c| c.leaves(out)),
        }
    }

    /// Inserts `new` next to `target`, reusing the parent split when its axis matches.
    fn split(&mut self, target: &Entity<TerminalView>, axis: Axis, new: Entity<TerminalView>) -> bool {
        match self {
            PaneNode::Leaf(t) if t == target => {
                let old = std::mem::replace(self, PaneNode::Split { axis, children: Vec::new() });
                if let PaneNode::Split { children, .. } = self {
                    children.push(old);
                    children.push(PaneNode::Leaf(new));
                }
                true
            }
            PaneNode::Leaf(_) => false,
            PaneNode::Split { axis: a, children } => {
                if *a == axis {
                    if let Some(i) = children.iter().position(|c| matches!(c, PaneNode::Leaf(t) if t == target)) {
                        children.insert(i + 1, PaneNode::Leaf(new));
                        return true;
                    }
                }
                children.iter_mut().any(|c| c.split(target, axis, new.clone()))
            }
        }
    }

    /// Removes `target`; returns false when this node itself is the removed leaf.
    fn remove(&mut self, target: &Entity<TerminalView>) -> bool {
        match self {
            PaneNode::Leaf(t) => t != target,
            PaneNode::Split { children, .. } => {
                children.retain_mut(|c| c.remove(target));
                if children.len() == 1 {
                    *self = children.pop().unwrap();
                }
                !matches!(self, PaneNode::Split { children, .. } if children.is_empty())
            }
        }
    }
}

pub enum TabContent {
    Terminal { root: PaneNode, focused: Entity<TerminalView> },
    Diff(Entity<DiffView>),
}

pub struct Tab {
    id: usize,
    content: TabContent,
    title: String,
}

pub enum SessionEvent {
    Empty,
}

/// Tabs and terminal panes for one workspace; terminals keep running while the workspace is hidden.
pub struct WorkspaceSession {
    pub workspace_id: String,
    cwd: PathBuf,
    shell: String,
    style: TerminalStyle,
    tabs: Vec<Tab>,
    active: usize,
    next_id: usize,
    focus: FocusHandle,
    installed_agents: Vec<&'static AgentSpec>,
    terminal_subscriptions: HashMap<EntityId, Subscription>,
}

impl EventEmitter<SessionEvent> for WorkspaceSession {}

impl Focusable for WorkspaceSession {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.tabs.get(self.active).map(|t| &t.content) {
            Some(TabContent::Terminal { focused, .. }) => focused.focus_handle(cx),
            Some(TabContent::Diff(d)) => d.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl WorkspaceSession {
    pub fn new(workspace_id: String, cwd: PathBuf, shell: String, style: TerminalStyle, cx: &mut Context<Self>) -> Self {
        crate::modals::spawn_agent_detection(cx, |this: &mut Self, found, _| this.installed_agents = found);
        Self {
            workspace_id,
            cwd,
            shell,
            style,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            focus: cx.focus_handle(),
            installed_agents: Vec::new(),
            terminal_subscriptions: HashMap::new(),
        }
    }

    pub fn set_style(&mut self, style: TerminalStyle, cx: &mut Context<Self>) {
        self.style = style.clone();
        for tab in &self.tabs {
            if let TabContent::Terminal { root, .. } = &tab.content {
                let mut leaves = Vec::new();
                root.leaves(&mut leaves);
                for t in leaves {
                    t.update(cx, |t, cx| t.set_style(style.clone(), cx));
                }
            }
        }
    }

    pub fn open_terminal_tab(&mut self, agent: Option<&AgentSpec>, prompt: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let input = agent.map(|a| agents::launch_line(a, prompt));
        let Some(terminal) = self.new_terminal(input, window, cx) else { return };
        let id = self.next_id;
        self.next_id += 1;
        let title = agent.map(|a| a.display_name.to_string()).unwrap_or_else(|| "Terminal".into());
        self.tabs.push(Tab { id, content: TabContent::Terminal { root: PaneNode::Leaf(terminal.clone()), focused: terminal.clone() }, title });
        self.active = self.tabs.len() - 1;
        window.focus(&terminal.focus_handle(cx));
        cx.notify();
    }

    fn new_terminal(&mut self, input: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<TerminalView>> {
        let (session, events) = match TerminalSession::spawn(&self.shell, &self.cwd, TerminalSize { cols: 100, rows: 30 }) {
            Ok(spawned) => spawned,
            Err(err) => {
                eprintln!("orca: failed to start terminal: {err:#}");
                return None;
            }
        };
        let style = self.style.clone();
        let terminal = cx.new(|cx| TerminalView::new(session, events, style, input, window, cx));
        let sub = cx.subscribe_in(&terminal, window, |this, terminal, event, window, cx| match event {
            TerminalEvent::Focused => {
                for tab in &mut this.tabs {
                    if let TabContent::Terminal { root, focused } = &mut tab.content {
                        let mut leaves = Vec::new();
                        root.leaves(&mut leaves);
                        if leaves.contains(terminal) {
                            *focused = terminal.clone();
                        }
                    }
                }
                cx.notify();
            }
            TerminalEvent::TitleChanged => cx.notify(),
            TerminalEvent::Exited => this.remove_terminal(terminal, window, cx),
        });
        self.terminal_subscriptions.insert(terminal.entity_id(), sub);
        Some(terminal)
    }

    pub fn open_diff(&mut self, view: Entity<DiffView>, title: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.title == title && matches!(t.content, TabContent::Diff(_))) {
            self.tabs[i].content = TabContent::Diff(view.clone());
            self.active = i;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs.push(Tab { id, content: TabContent::Diff(view.clone()), title });
            self.active = self.tabs.len() - 1;
        }
        window.focus(&view.focus_handle(cx));
        cx.notify();
    }

    fn remove_terminal(&mut self, terminal: &Entity<TerminalView>, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_subscriptions.remove(&terminal.entity_id());
        let mut emptied = None;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if let TabContent::Terminal { root, focused } = &mut tab.content {
                if !root.remove(terminal) {
                    emptied = Some(i);
                } else if focused == terminal {
                    let mut leaves = Vec::new();
                    root.leaves(&mut leaves);
                    if let Some(first) = leaves.first() {
                        *focused = first.clone();
                    }
                }
            }
        }
        match emptied {
            Some(i) => self.close_tab_at(i, window, cx),
            None => self.focus_active(window, cx),
        }
        cx.notify();
    }

    fn close_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        if let TabContent::Terminal { root, .. } = &tab.content {
            let mut leaves = Vec::new();
            root.leaves(&mut leaves);
            for t in leaves {
                self.terminal_subscriptions.remove(&t.entity_id());
            }
        }
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.tabs.is_empty() {
            cx.emit(SessionEvent::Empty);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Keeps keyboard focus inside the session after the focused pane or tab goes away.
    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_none() || self.focus.contains_focused(window, cx) {
            window.focus(&self.focus_handle(cx));
        }
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab { content: TabContent::Terminal { focused, .. }, .. }) = self.tabs.get(self.active) else { return };
        let target = focused.clone();
        let Some(new) = self.new_terminal(None, window, cx) else { return };
        if let Some(Tab { content: TabContent::Terminal { root, focused }, .. }) = self.tabs.get_mut(self.active) {
            root.split(&target, axis, new.clone());
            *focused = new.clone();
        }
        window.focus(&new.focus_handle(cx));
        cx.notify();
    }

    fn focus_next_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab { content: TabContent::Terminal { root, focused }, .. }) = self.tabs.get_mut(self.active) {
            let mut leaves = Vec::new();
            root.leaves(&mut leaves);
            if let Some(i) = leaves.iter().position(|l| l == focused) {
                let next = leaves[(i + 1) % leaves.len()].clone();
                window.focus(&next.focus_handle(cx));
                *focused = next;
            }
        }
        cx.notify();
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            self.active = index;
            let handle = self.focus_handle(cx);
            window.focus(&handle);
            cx.notify();
        }
    }

    fn tab_title(&self, tab: &Tab, cx: &App) -> String {
        if let TabContent::Terminal { focused, .. } = &tab.content {
            let t = focused.read(cx).title.trim();
            if !t.is_empty() {
                return t.chars().take(40).collect();
            }
        }
        tab.title.clone()
    }

    fn render_pane(&self, node: &PaneNode, path: String, focused: &Entity<TerminalView>, multi: bool, cx: &App) -> AnyElement {
        match node {
            PaneNode::Leaf(t) => {
                let t_ = tokens(cx);
                div()
                    .size_full()
                    .when(multi, |d| d.border_1().border_color(if t == focused { t_.ring } else { t_.border }))
                    .child(t.clone())
                    .into_any_element()
            }
            PaneNode::Split { axis, children } => {
                let id = SharedString::from(format!("pane-{path}"));
                let group = if *axis == Axis::Horizontal { h_resizable(id) } else { v_resizable(id) };
                group
                    .children(
                        children
                            .iter()
                            .enumerate()
                            .map(|(i, c)| resizable_panel().child(self.render_pane(c, format!("{path}.{i}"), focused, true, cx))),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_tab_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let this = cx.entity().downgrade();
        let installed = self.installed_agents.clone();
        div()
            .id("tab-bar")
            .flex()
            .items_center()
            .h(px(36.))
            .bg(t.card)
            .border_b_1()
            .border_color(t.border)
            .overflow_x_scroll()
            .children(self.tabs.iter().enumerate().map(|(i, tab)| {
                let active = i == self.active;
                let title = self.tab_title(tab, cx);
                let icon = if matches!(tab.content, TabContent::Diff(_)) { IconName::File } else { IconName::SquareTerminal };
                div()
                    .id(("tab", tab.id))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h_full()
                    .px_3()
                    .text_sm()
                    .border_r_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .when(active, |d| d.bg(t.background).text_color(t.foreground))
                    .when(!active, |d| d.text_color(t.muted_foreground).hover(|s| s.bg(t.secondary)))
                    .on_click(cx.listener(move |this, _, window, cx| this.activate(i, window, cx)))
                    .child(gpui_component::Icon::new(icon).small())
                    .child(title)
                    .child(
                        Button::new(("close-tab", tab.id))
                            .icon(IconName::Close)
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab_at(i, window, cx);
                            })),
                    )
            }))
            .child(
                Button::new("new-tab")
                    .icon(IconName::Plus)
                    .ghost()
                    .small()
                    .tooltip("New terminal")
                    .on_click(cx.listener(|this, _, window, cx| this.open_terminal_tab(None, None, window, cx))),
            )
            .child(
                Button::new("launch-agent").label("Agent").ghost().small().icon(IconName::Bot).dropdown_menu(move |mut menu, _, _| {
                    if installed.is_empty() {
                        return menu.item(PopupMenuItem::label("No agent CLIs found on PATH"));
                    }
                    for agent in &installed {
                        let agent: &'static AgentSpec = agent;
                        let this = this.clone();
                        menu = menu.item(PopupMenuItem::new(agent.display_name).on_click(move |_, window, cx| {
                            let _ = this.update(cx, |this, cx| this.open_terminal_tab(Some(agent), None, window, cx));
                        }));
                    }
                    menu
                }),
            )
    }
}

impl Render for WorkspaceSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let body: AnyElement = match self.tabs.get(self.active).map(|t| &t.content) {
            Some(TabContent::Terminal { root, focused }) => {
                let multi = matches!(root, PaneNode::Split { .. });
                let id = self.tabs[self.active].id;
                self.render_pane(root, format!("{}-{id}", self.workspace_id), focused, multi, cx)
            }
            Some(TabContent::Diff(d)) => d.clone().into_any_element(),
            None => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(t.muted_foreground)
                .child("No terminals open")
                .child(
                    Button::new("empty-new-terminal")
                        .label("New terminal")
                        .icon(IconName::SquareTerminal)
                        .on_click(cx.listener(|this, _, window, cx| this.open_terminal_tab(None, None, window, cx))),
                )
                .into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .key_context("WorkspaceSession")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background)
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_terminal_tab(None, None, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_tab_at(this.active, window, cx)))
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| this.split(Axis::Horizontal, window, cx)))
            .on_action(cx.listener(|this, _: &SplitDown, window, cx| this.split(Axis::Vertical, window, cx)))
            .on_action(cx.listener(|this, _: &FocusNextPane, window, cx| this.focus_next_pane(window, cx)))
            .on_action(cx.listener(|this, _: &ClosePane, window, cx| {
                if let Some(Tab { content: TabContent::Terminal { focused, .. }, .. }) = this.tabs.get(this.active) {
                    let f = focused.clone();
                    this.remove_terminal(&f, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                let n = this.tabs.len().max(1);
                this.activate((this.active + 1) % n, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                let n = this.tabs.len().max(1);
                this.activate((this.active + n - 1) % n, window, cx)
            }))
            .child(self.render_tab_bar(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}
