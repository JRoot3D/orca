use gpui::{App, Hsla, Rgba, Window};
use gpui_component::{Theme, ThemeMode};
use orca_core::settings::ThemeMode as OrcaThemeMode;

/// Orca design tokens, from `src/renderer/src/assets/main.css` in the Electron app.
pub struct Tokens {
    pub background: Rgba,
    pub editor_surface: Rgba,
    pub foreground: Rgba,
    pub card: Rgba,
    pub primary: Rgba,
    pub primary_foreground: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub muted_foreground: Rgba,
    pub accent: Rgba,
    pub accent_foreground: Rgba,
    pub border: Rgba,
    pub input: Rgba,
    pub ring: Rgba,
    pub destructive: Rgba,
    pub sidebar: Rgba,
    pub sidebar_foreground: Rgba,
    pub sidebar_accent: Rgba,
    pub sidebar_primary: Rgba,
}

pub const DARK: Tokens = Tokens {
    background: rgb_const(0x0a0a0a),
    editor_surface: rgb_const(0x1e1e1e),
    foreground: rgb_const(0xf0f0f0),
    card: rgb_const(0x171717),
    primary: rgb_const(0xe5e5e5),
    primary_foreground: rgb_const(0x171717),
    secondary: rgb_const(0x262626),
    muted: rgb_const(0x262626),
    muted_foreground: rgb_const(0xacacac),
    accent: rgb_const(0x404040),
    accent_foreground: rgb_const(0xf0f0f0),
    border: rgba_const(0xffffff12),
    input: rgba_const(0xffffff26),
    ring: rgb_const(0x737373),
    destructive: rgb_const(0xff6568),
    sidebar: rgb_const(0x171717),
    sidebar_foreground: rgb_const(0xf0f0f0),
    sidebar_accent: rgb_const(0x262626),
    sidebar_primary: rgb_const(0x1447e6),
};

pub const LIGHT: Tokens = Tokens {
    background: rgb_const(0xffffff),
    editor_surface: rgb_const(0xffffff),
    foreground: rgb_const(0x0a0a0a),
    card: rgb_const(0xffffff),
    primary: rgb_const(0x171717),
    primary_foreground: rgb_const(0xfafafa),
    secondary: rgb_const(0xf5f5f5),
    muted: rgb_const(0xf5f5f5),
    muted_foreground: rgb_const(0x696969),
    accent: rgb_const(0xf5f5f5),
    accent_foreground: rgb_const(0x171717),
    border: rgb_const(0xe5e5e5),
    input: rgb_const(0xe5e5e5),
    ring: rgb_const(0xa1a1a1),
    destructive: rgb_const(0xe40014),
    sidebar: rgb_const(0xfafafa),
    sidebar_foreground: rgb_const(0x0a0a0a),
    sidebar_accent: rgb_const(0xebebeb),
    sidebar_primary: rgb_const(0x1447e6),
};

const fn rgb_const(hex: u32) -> Rgba {
    rgba_const((hex << 8) | 0xff)
}

const fn rgba_const(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 24) & 0xff) as f32 / 255.0,
        g: ((hex >> 16) & 0xff) as f32 / 255.0,
        b: ((hex >> 8) & 0xff) as f32 / 255.0,
        a: (hex & 0xff) as f32 / 255.0,
    }
}

pub fn tokens(cx: &App) -> &'static Tokens {
    if Theme::global(cx).mode.is_dark() { &DARK } else { &LIGHT }
}

/// Applies Orca's tokens on top of gpui-component's theme so shared widgets match the app.
pub fn apply(mode: OrcaThemeMode, window: Option<&mut Window>, cx: &mut App) {
    let gc_mode = match mode {
        OrcaThemeMode::Dark => ThemeMode::Dark,
        OrcaThemeMode::Light => ThemeMode::Light,
    };
    Theme::change(gc_mode, window, cx);
    let t = if mode == OrcaThemeMode::Dark { &DARK } else { &LIGHT };
    let h = |c: Rgba| -> Hsla { c.into() };
    let theme = Theme::global_mut(cx);
    let c = &mut theme.colors;
    c.background = h(t.background);
    c.foreground = h(t.foreground);
    c.border = h(t.border);
    c.input = h(t.input);
    c.ring = h(t.ring);
    c.muted = h(t.muted);
    c.muted_foreground = h(t.muted_foreground);
    c.accent = h(t.accent);
    c.accent_foreground = h(t.accent_foreground);
    c.primary = h(t.primary);
    c.primary_foreground = h(t.primary_foreground);
    c.secondary = h(t.secondary);
    c.danger = h(t.destructive);
    c.popover = h(t.card);
    c.popover_foreground = h(t.foreground);
    c.sidebar = h(t.sidebar);
    c.sidebar_foreground = h(t.sidebar_foreground);
    c.sidebar_border = h(t.border);
    c.sidebar_accent = h(t.sidebar_accent);
    c.list_active = h(t.sidebar_accent);
    c.list_active_border = h(t.border);
    c.tab_bar = h(t.card);
    c.tab = h(t.card);
    c.tab_active = h(t.background);
    c.title_bar = h(t.card);
    c.title_bar_border = h(t.border);
}
