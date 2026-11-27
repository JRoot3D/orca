use gpui::{App, KeyBinding, actions};

actions!(
    orca,
    [
        Quit,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        SplitRight,
        SplitDown,
        ClosePane,
        FocusNextPane,
        NewWorkspace,
        AddRepo,
        ToggleSidebar,
        ToggleSourceControl,
        OpenSettings,
        RefreshWorkspaces,
    ]
);

actions!(terminal, [Copy, Paste, SendTab, SendBackTab, ClearScrollback]);

/// macOS uses cmd; elsewhere ctrl-shift so plain ctrl keys reach the terminal.
fn primary(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        return format!("cmd-{keys}");
    }
    // Shifted punctuation arrives as its shifted character, so bind that instead of shift-<key>.
    match keys {
        "," => "ctrl-<".into(),
        "]" => "ctrl-}".into(),
        _ => format!("ctrl-shift-{keys}"),
    }
}

pub fn bind(cx: &mut App) {
    let p = primary;
    cx.bind_keys([
        KeyBinding::new(&p("q"), Quit, None),
        KeyBinding::new(&p("t"), NewTab, None),
        KeyBinding::new(&p("w"), CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new(&p("d"), SplitRight, None),
        KeyBinding::new(&p("e"), SplitDown, None),
        KeyBinding::new(&p("x"), ClosePane, None),
        KeyBinding::new(&p("]"), FocusNextPane, None),
        KeyBinding::new(&p("n"), NewWorkspace, None),
        KeyBinding::new(&p("o"), AddRepo, None),
        KeyBinding::new(&p("b"), ToggleSidebar, None),
        KeyBinding::new(&p("g"), ToggleSourceControl, None),
        KeyBinding::new(&p(","), OpenSettings, None),
        KeyBinding::new(&p("c"), Copy, Some("Terminal")),
        KeyBinding::new(&p("v"), Paste, Some("Terminal")),
        KeyBinding::new(&p("k"), ClearScrollback, Some("Terminal")),
        KeyBinding::new("tab", SendTab, Some("Terminal")),
        KeyBinding::new("shift-tab", SendBackTab, Some("Terminal")),
    ]);
}
